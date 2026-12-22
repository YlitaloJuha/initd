[← Manual](README.md) · [initd](../../README.md)

# Chat and agents

[Sending and reviewing](#sending-and-reviewing) · [Background agents](#background-agents) · [Usage](#usage) · [Keeping up with providers](#keeping-up-with-providers)

## Sending and reviewing

The paperclip lets you reference files or folders in the project, attach documents, or add an image from disk or the clipboard. Open the model menu to switch providers or toggle FreeHand for the selected model. Search by model name or ID, star favorites, and choose a reasoning level. Use the permission button next to the model to review each mode. The most permissive modes require confirmation.

Choose **Attach documents…** or insert a file reference. **MarkItDown** appears beside **Preview prompt** for PDF, DOCX, PPTX, XLS, XLSX, CSV and HTML files. It starts off for each draft. Turn it on to extract Markdown locally with [Microsoft MarkItDown](https://github.com/microsoft/markitdown). If needed, **Install MarkItDown** creates a private environment using uv (selects Python 3.13) or Python 3.11–3.14. Only the install action downloads the readers.

Use **Preview prompt** to check the extracted text. Turning the button off leaves the visible file references in the message. Removing a reference removes its text. Queued prompts keep the conversion you reviewed, even if the source changes. Like other drafts, extracted text is saved locally. Each file can be up to 32 MiB and the converted attachments together can be up to 128 KiB. If conversion fails, retry or turn it off before sending.

Type `@` at a word boundary to search indexed workspace files. Start a prompt with `/` for commands. With Codex, type `$` to look up [enabled skills](https://developers.openai.com/codex/app-server/) for the working directory. With Claude, use [slash skills](https://code.claude.com/docs/en/skills) such as `/review`. The app sends the visible skill name and arguments.

Use the arrow keys to select a suggestion, Tab to insert it or Escape to dismiss it. Enter completes a partial match. Enter on a complete command runs it. Use `/model`, `/effort`, `/permissions` and `/skills` without arguments for the corresponding controls. Commands marked **Terminal** show instructions for using the CLI.

Enable **Settings → Appearance → In chat → Suggest next reply** to see a grey draft when a provider offers one. Press **Tab** in the empty composer to insert it, then edit or send with **Enter**. Typing or pressing **Escape** dismisses the hint. Suggestions are off by default and can use extra tokens. If Claude supplies no suggestion within three seconds, initd asks in a temporary copy of the conversation with tools disabled. Codex uses a separate request in the same conversation.

- **Enter** sends. **Shift+Enter** adds a line. **Ctrl+Enter** (**⌘Enter** on macOS) adds a waiting prompt. While a turn runs or the queue is on hold, Enter leaves the draft in place and shows the queue shortcut. If chat is idle, choose **Start queue** or send a new prompt with Enter to run it first. Waiting prompts run separately in order. **×** removes a row.
- **Steer now** sends a text correction to the running turn once the provider is ready. Keep the same provider and FreeHand setting. The turn keeps its original model and permissions. Steering sends only the visible text, without adding macros. Queue commands, documents and images separately. You can steer again after the provider confirms reading the correction. If delivery remains uncertain when the turn ends, initd keeps the text in chat and pauses the queue. Check the conversation before resending.
- **Edit a waiting prompt** by selecting its row, or press **Alt+↑** (**Option+↑** on macOS) at the start of the composer to edit the latest editable prompt. The main draft stays separate. **Save** or **Ctrl+Enter** (**⌘Enter** on macOS) saves the text in place with the original attachments, model and settings. **Esc** cancels. Clear and compact commands can only be removed. If the preceding turn finishes during an edit, the queue waits for **Resume queue**. Stop, a failure and reopening initd can also hold the queue.
- **Activity** shows the current action, elapsed time and any failed steps just above the composer. Hover for provider timing. Two minutes of silence with nothing running highlights the last activity. Select the line to expand the steps, then select an individual step to see its input and output. On a finished reply, expand the step count beside the provider name and select a step to reopen its details, even after restarting initd. Use **Previous** and **Next** for long results. **Copy output** copies all pages, preserving whitespace. initd keeps the text supplied by the provider. It cannot restore text the provider omitted or clipped.
- **Reasoning summary** appears above the answer when the provider supplies a readable summary. Select it to expand or collapse it. The summary and step results stay out of **Copy reply**, **Reply** and **Ask**. Older messages keep the information originally saved.
- **Settings → Appearance → In chat → Save tool output and reasoning summaries** is on by default. Turn it off to keep only step names, timing and failures with future replies. Tool output can contain private code, paths or credentials. Local history is unencrypted. Changing this setting leaves earlier history intact.
- **Questions from Claude or Codex** use the full chat column and up to half its height. Scroll through longer lists of choices with **Skip** and **Send answers** below the list.
- **Files in replies** open in initd when you click a path such as `src/cart.rs`. A reference such as `cart.rs:42` jumps to that line. Right-click a file link to copy its path or, on Windows, choose **Open with…** for a file inside the session folders. Put paths with spaces in quotes or inline code.
- **Provider icons** beside the author identify Claude and Codex as replies arrive and in saved history. **FreeHand mode** marks replies that used it, even after you switch it off.
- **Reading replies** supports headings, lists, tables, quotes and highlighted code. Web links open in the browser. Each code block has independent wrap and copy controls. Very large or complex replies fall back to selectable source text. Long prompts fold after seven lines. **Show full message** expands one. Scroll up to read while work continues and use **Jump to latest** or **New reply** to return.
- **Chapters** appear in the left margin after your second prompt. Hover over a mark to preview the prompt and reply, or click it to jump to that turn. The darker or brighter mark tracks your place. If the marks fill the margin, scroll over them to reach older turns.
- **Reply actions** appear on hover or keyboard focus. Copy keeps the original Markdown. **Reply** appends a quote to the current draft. **Ask Claude** and **Ask Codex** put the full reply in an empty draft for the other provider. None of these actions sends a message.
- **Context** shows usage and limits when the connector reports them. Queue a manual compact or set an automatic threshold in tokens. The provider controls compaction and may impose its own limit.
- **Models** come from [Codex app-server](https://developers.openai.com/codex/app-server/) and [Claude Code](https://code.claude.com/docs/en/cli-reference) on this computer. Pick an explicit model to see the efforts it advertises, including Persistent where available. Fast only appears on a supporting model. Subscription limits and charges still apply.
- **Macro** is optional for each provider and model. Open the model menu beside the prompt, choose an explicit model and select **Macro**. Write your text, preview it and enable it for this session. A new session or a change of model starts with it off. A macro is added once per prompt. Commands skip it. The queue and schedules keep the version you chose at the time.
- **Permissions** are per provider. Claude offers manual review, plan, accept edits, deny prompts, supported Auto mode and confirmed bypass. Codex offers untrusted or on-request workspace approvals, read only, workspace with approvals denied and confirmed full access. A request to broaden access can be declined.
- **Questions and approvals** appear above the composer. Answer or skip a question without disturbing your next draft. Approvals show the requesting agent and the command, file paths or permission scope when available. A withdrawn request disappears. Some Codex replies offer follow-up choices. Choosing one prepares a draft for you to review and send.
- **Commands** include `/new`, `/same`, `/sessions`, `/settings`, `/help`, `/compact` and `/clear`. Use `/clear`, `/clean` or `/reset` to start fresh with the selected provider. A `~~` divider marks the break. Earlier messages from that conversation stay visible with a slight fade. Queue it with Ctrl+Enter to run after the current turn. `/model name`, `/effort level` and `/fast` choose what the composer menus choose, `/context` opens the context readout and `/exit` closes the tab. Interactive menus such as `/plugins` stay local. initd keeps your draft and shows how to use the provider terminal, including a copyable plugin listing command. It never simulates keystrokes or opens a terminal for you. Unrecognised Claude commands may be skills and go through unchanged. Unknown Codex commands stay in the composer.
- The **thumbnail stack** follows the images in the conversation (PNG, JPEG and WebP). Code and other files a turn changed stay in the transcript and Git changes. Attach a file reference with **paperclip → Insert file path** or paste an image. Its thumbnail has a remove button in the corner and opens a viewer over the dimmed window. Choose **Annotate** there to mark it with Marker or Highlight in five colours, with Undo. Apply saves a new attachment. Discard preserves the previous one. Images you sent show as thumbnails above your message in the conversation and open in the same preview. Attachments are resized to at most 2,048 pixels on the longest side and limited to 5 MiB per PNG.

## Automations

1. Open a session with a working folder. Write a text prompt in the composer and choose a provider, model and restricted permission mode. Schedules exclude attachments, slash commands and unrestricted access.
2. Click the **clock** at the bottom of the left rail and choose **New**. Click the button beside **Local time**. Enter the hour and minute in 24-hour time, then toggle the days you want. **Daily** and **Weekdays** are shortcuts.
3. Switch individual folders on or off or choose **+ Add folders…**. Select at least one folder and one day. Turn on **Use worktree** for each Git root that needs an isolated checkout. Choose **Done** to apply your choices or **Cancel** to discard them.
4. Review the draft and folders. Turn on **Start paused** to save without running. Click **Schedule draft**.
5. **Saved** lists schedules across sessions. Click a time button to edit the schedule. The switch pauses or resumes it. **Remove** asks for confirmation.

Keeping the same folders runs the prompt in the original session. Changing folders creates a separate session for the automation. The original conversation stays where it is. Sessions sharing a folder can still edit the same files. If a saved prompt includes project rules, create a new automation to use different folders.

**Worktrees.** Saving creates one persistent checkout and branch per isolated repository, starting at its last commit. Uncommitted files stay in the original folder. Each run reuses that checkout. Other folders stay shared. Check the branch under **Saved**. If the checkout or branch no longer matches, the automation skips the run. Review changes in **Git worktrees…**. Removing an automation or switching back to shared folders keeps its checkout and branch. Remove the schedule before cleaning up its worktree. If setup is interrupted, check **Git worktrees…** for completed checkouts.

The schedule keeps a copy of the prompt and its settings, including any enabled macro. Expand **Saved Claude instructions** or **Saved Codex instructions** to inspect an included macro. Editing your chat draft later leaves that copy unchanged. initd must be open at the scheduled time. Busy or paused sessions and missed times are skipped.

## Background agents

Ask Claude or Codex to run a task in the background. When the CLI reports ongoing work, initd keeps that process open after the reply. Switch sessions or keep chatting. Late answers, file changes and permission requests stay with the original session. **Needs you** marks a request waiting for an answer.

**Delegating to Codex on Windows.** Try “Use `spawn_agent` to start a subagent named `checker`. Only the child should run the command. Wait for its result.” Use lowercase letters, digits and underscores in task names. When a normal chat mentions `spawn_agent`, subagents or delegation, initd gives Codex a reminder about valid names and the parent's role. It leaves your message, permissions and CLI settings intact. Codex decides which tools to call. If you asked for child-only work, check the **Subagent** label and the command before approving. Decline an unexpected parent request.

**If Codex on Windows never starts a child agent**, run `codex features list` in PowerShell. With Codex CLI 0.178.0, nested approvals worked in some Windows chats with the default settings. Try a fresh chat first. In earlier tests, enabling `multi_agent_v2` helped when Codex repeatedly failed to start a child. If it is listed as stable and disabled, you can opt in with `codex features enable multi_agent_v2`. This changes your Codex CLI configuration for other projects too. Restart initd and try a fresh chat. If you enabled it here, use `codex features disable multi_agent_v2` to turn it off again. FreeHand and read-only managed turns keep child agents disabled.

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

Keep initd open. After an unexpected exit, initd marks interrupted work and pauses the queue for review. It never silently restarts an agent. See [CLI lifetimes and event handling](../provider-compatibility.md#background-work) and the [signed-in test results](../provider-compatibility.md#signed-in-checks-on-macos).

## Usage

Open the chart icon, `/usage` or `/stats` for a dashboard inspired by [T3 Code’s usage view](https://github.com/pingdotgg/t3code/blob/main/docs/user/usage.md). Press T, C or L for tokens, cost or limits. Ctrl or Command plus Shift and 1–4 select 24 hours, 7 days, 30 days or 90 days. Filter by provider, speed or current session from the header. Under **Breakdown**, choose Model, Day or Session to see where usage came from.

- **Tokens** shows input, output, cache reads and writes, cache hit rate and model breakdowns. Reasoning tokens count towards output. Metered background follow-ups appear in the turn totals with a separate background count. Time spent waiting for an agent is excluded from their mean response time.
- **Cost** estimates the API value in USD. Actual subscription charges can differ. The app prefers a CLI-reported amount when available and splits it by token type when the model’s rate is known. Cache savings compare cache reads with the same tokens billed as new input. Choose a model to override prices locally. The built-in rates use standard short-context [Claude pricing](https://platform.claude.com/docs/en/about-claude/pricing) and [OpenAI pricing](https://developers.openai.com/api/docs/pricing/) checked on 16 December 2026. Missing rates or unknown Fast premiums can leave entries unpriced. Long contexts, regional pricing and tool fees can change the total.
- **Limits** or `/usage-limits` shows each CLI’s last reported account windows and reset times. Where the window length is known, a mark on the bar shows where even spending would be and an arrow shows whether you are ahead of or under that pace. Signed-in Codex can refresh on demand with the refresh button. Claude updates on rate limit events. [Claude Code’s terminal commands](https://code.claude.com/docs/en/commands) also include `/usage`. Snapshots can go stale after an account switch.
- **Code index** shows [code intelligence](workspace.md#code-intelligence) lookups across all sessions on this device. Choose **All time**, a shorter period or **Today**. Filter by your own searches, all agents, Claude or Codex. The chart and table use local calendar days. Ctrl or Command plus Shift and 1 selects today in this view.
- **Local history** is optional. Grant a single scan per provider to include other CLI sessions on this computer. The scan reads Claude project logs or Codex sessions and archives, including compressed `.jsonl.zst` rollouts. These files can contain prompts and replies. The scan keeps usage metadata in memory, skips known initd threads and uploads nothing. The limits are 90 days, 20,000 files, 512 MiB of data including decompression and 250,000 records. Use **Forget imported counts** or quit to clear them.

## Keeping up with providers

**Providers** watches the installed executables for changes once a minute. On Windows, initd also checks `%LOCALAPPDATA%\Programs\OpenAI\Codex\bin\codex.exe` when the standalone Codex CLI is missing from PATH. A successful discovery refreshes the menus and records newly available models, efforts and modes.

To check initd itself, open **Settings → About → Check for updates now**. This contacts GitHub once without changing your preference. Turn on **Check for initd updates** on the welcome screen or in **Settings → About** for a daily check while initd is open. Automatic checks are off by default. When a newer stable version is available, the package icon opens the release link in Settings. You choose whether to download and install it.

Open **Providers** to compare each installed CLI with its public `latest` version on npm. The panel reuses successful checks for one hour. **Check again** refreshes both the local installation and the published version. **Up to date** means the versions match. **Ahead of latest** can appear for a preview build. A failed check leaves the update status unknown.

**Update to…** appears only when a newer release is confirmed for a standalone CLI. It asks for confirmation before running the provider’s updater, which follows its own configured release channel. Afterward initd checks both versions again. Update bundled CLIs through their supplying app.

If a CLI changes after inspection, initd pauses the affected queue. Use **Providers → Check again** and review the prompt before retrying. An open Codex conversation may need to be closed in the other client. initd never takes over another writer or automatically resends a failed prompt. The [CLI compatibility review](../provider-compatibility.md) covers retries, permissions, usage accounting and which background events are visible.

**Provider updates → Check now** reads [Claude releases](https://claude.com/changelog), [Codex releases](https://developers.openai.com/codex/changelog/) and public [npm release tags](https://docs.npmjs.com/cli/v11/commands/npm-dist-tag/) for the two CLIs. Filter **Desktop mentions**, pin ideas, add notes and copy your shortlist. You can opt into a daily check while open. Feed coverage depends on the publishers. Release notes never install code or turn on settings. A desktop announcement can appear before the local CLI supports it.

The UI communicates directly with CLI processes over standard input and output. It sends the current turn and resumes using the provider’s thread ID. Images use local paths for Codex and inline PNG data for Claude. Feed requests use curl with compression and conditional requests where available. The providers control network transport and billing. Local message sizes do not measure internet traffic.

---

[Manual](README.md) · [Reviews and automation →](workflows.md)
