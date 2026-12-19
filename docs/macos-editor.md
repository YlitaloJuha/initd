# initd · Legacy Swift editor for macOS

The [shared Rust desktop app](../README.md) is the default on macOS and Windows. This page covers the original AppKit target in `Sources/`, which keeps separate app data.

The original [AppKit editor](../Sources/) opens ordinary files and folders that span several Git repositories. For the Rust desktop app, Windows ARM64, [local workflows](manual/workflows.md#local-workflows) and [persistent background agents](manual/chat.md#background-agents), see the [main README](../README.md).

In the Swift editor, each chat tab belongs to one provider. **Council** asks the other provider to review an existing answer. In the Rust app, each provider has its own conversation in a session. **Ask** prepares a draft. **Delegate** assigns a worker to assist the lead provider in a local workflow.

Open a file or folder with ⌘O. Files live in the centre, with the folder tree on the left.
Click a file to keep it open. When you close the last tab, type in the untitled note and press ⌘S to save it.
Open Chat with ⌘3 or the embedded browser with ⌘5. Both use the right panel.

## What it does

- **One folder session.** The folder owns the tabs, splits, tree expansion and default conversation.
  The up arrow opens the parent folder. A folder’s context menu can make it the session root.
- **Git per file.** The nearest discovered repository supplies the branch, diff and Git actions.
  Loose files have no Git target. Opening files or expanding folders continues the initial bounded scan.
- **Black appearance.** The dark palette follows [T3 Code](https://github.com/pingdotgg/t3code).
  Light and Match System remain available in Settings.
- **Optional chat.** A conversation can span sibling repositories. Earlier repository conversations remain in Agent Sessions.
- **Review what changed.** Inspect the diff, accept or revert a hunk, or rewind files when Claude has a checkpoint.
- **Edit with Claude (⌘I).** Select lines, say what to change, and the proposal appears in place as a diff you accept
  or reject.
- **Editing.** Use several carets (⌥-click, ⌃G, ⌥-drag), line commands (⌘/, ⌘D, ⌘⌫, ⌥⇧↑ ↓) and a split editor (⌘\). The gutter shows blame and change marks you can revert.
- **Navigation.** Find or replace in files (⇧⌘F, ⇧⌘R), go to a declaration (⌘B), find usages (⌥F7), search symbols (⌥⌘O) or open recent files (⌘E).
- **Rename (⇧F6).** Review matches and choose which ones to change before writing. Some local names can be resolved directly. Other matches can be checked with Claude.
- **Runs and problems.** Scripts run in the Run window, a tab per run, and Stop ends that run's whole process tree.
  `file:line` in output and in the conversation is a link. Errors from a run show in the editor and in Problems (F2).
  A run's localhost server opens in the side browser.
- **Git.** The branch menu and Commit panel operate on one working copy at a time.
- **Chat and MCP.** Both providers can use initd’s read tools when the local server is available.
  Share a snapshot or explicitly attach or pin an unsaved file. Both can open files and read checks and run output.
  Claude can also request permission to start or stop scripts in Run.

## Connect Claude Code and Codex

Open **Chat** (⌘3) and click the provider name above the message box, or open **Settings → Agents**.
Editing works before setup. Each CLI has its own status, so you can use one while connecting the other.

1. For a missing CLI, choose **Install…**. Review the official command and choose **Run installer**.
2. Choose **Sign in** for Claude or ChatGPT and complete the CLI’s browser flow. The CLI keeps the account credentials. If you already signed in from Terminal, choose **Check again**.
3. Choose **Use Codex** or **Use Claude** in a blank chat. The draft stays in place. In a conversation with history, **New chat** opens the other provider in its own tab. Return to the original tab to pick up that thread.
4. Choose the model and effort below the message box. The default comes from each CLI. Codex models come from the installed CLI’s catalogue. **Plan first** uses a read-only Codex turn. Turn it off to allow implementation.

Each conversation keeps its provider and thread ID. [Claude](../Sources/Claude/ClaudeSession.swift) keeps its CLI process open. [Codex](../Sources/Claude/CodexSession.swift) starts a local app-server for each active turn and resumes the thread for follow-ups. Its normal turns use the workspace-write sandbox and request command approvals under the untrusted policy. ⌘I remains Claude-specific. Switching providers does not copy the transcript.

## Chat in a folder session

**Keep a standing instruction.** Open Chat (⌘3), click **Folder rules**, then **Use example** or write your own.
Choose **Save and enable**. For example, a folder with two services might use this rule.

> Follow AGENTS.md and the agreed architecture. Keep persistence in the existing repository layer.
> If the plan needs to change, explain the blocker and ask first. Run the relevant tests before claiming success.

**Rules on** means initd adds the text once to each ordinary outgoing chat message, including follow-ups
and messages steered into a running turn. Queued messages keep the rules in effect when submitted. The
rule is stored locally for this folder across launches and chats. Use **Save paused** to keep it without
sending it, or clear the text and choose **Clear rules**. Leave out secrets. The text uses context on
each turn and guides the model without enforcing compliance. Disabling it cannot retract earlier messages.
Slash commands, approval responses and the model’s own output stay unchanged.

**Choose the subject.** ⌘L focuses Chat. To ask about specific code, select it and click **Ask in Chat**
in the editor. The removable chip holds the exact text at attachment time, including unsaved edits.
With no selection, this action shares the file by path. **+ → Share editor snapshot** captures both panes’
tabs, the active cursor and the focused selection for that message’s MCP request. Ordinary prompts omit
that snapshot. The CLI keeps its usual access to the folder on disk.

**Get a second opinion with Council.** Click **Ask Codex** after a Claude answer or **Ask Claude** after a Codex answer.
Check the editable brief before confirming. It starts with the latest question, final answer and active folder rules.
Add any evidence you want checked. The reviewer runs separately and uses its own subscription allowance.
Continue editing, stop the review or open the verdict to see agreement, concerns or a request for more context.
**Draft feedback** writes an editable follow-up to the original chat. You decide whether to send it.
An earlier review stays tied to the original question. Dismiss it to review a newer answer.

## initd, VS Code and JetBrains IDEs

This is the historical design comparison retained with the Swift editor on 16 December 2026. The initd column describes the macOS editor only. See the [Swift checklist](../CHECKLIST.md#swift-editor) for implementation and verification status. The other columns reflect the original comparison of default installations and may differ in newer releases.

✅ built in · 🟡 partly · ❌ unavailable · — outside the Swift editor’s scope

### Agent

| | initd | VS Code | JetBrains IDEs |
|---|---|---|---|
| Agent conversation as the main view | Optional right panel | 🟡 chat side panel | 🟡 AI chat tool window (Air: ✅) |
| Several agent sessions as tabs, across repos | ✅ | 🟡 | 🟡 |
| A session on its own branch (worktree) | ✅ When the session folder is a repository | 🟡 | 🟡 |
| Sessions from other apps, watched | Parked | ❌ | ❌ |
| Inline edit on a selection, shown as a diff | ✅ ⌘I | ✅ ⌘I | ✅ |
| Accept or revert each change Claude made | ✅ | ✅ | ✅ |
| Rewind a turn's file changes | ✅ Claude checkpoints | ✅ | 🟡 |
| Agent sees open files, unsaved edits and selection | ✅ Explicit sharing | ✅ | ✅ |
| Agent runs scripts in a visible Run window | ✅ Claude with permission | 🟡 terminal | 🟡 |
| Automatic Git approval policy | ✅ Claude Git rules. Codex approval requests go to the user. | ❌ | ❌ |
| Inline completions as you type | — Claude writes | ✅ | ✅ |

### Editing

| | initd | VS Code | JetBrains IDEs |
|---|---|---|---|
| Syntax colours | ✅ | ✅ | ✅ |
| Several carets, column selection | ✅ | ✅ | ✅ |
| Toggle comment, duplicate, delete, move line | ✅ | ✅ | ✅ |
| Auto-closed brackets and quotes, matching bracket | ✅ | ✅ | ✅ |
| Keeps a file's encoding, line endings and indentation | ✅ | ✅ | ✅ |
| Split editor | 🟡 two groups | ✅ | ✅ |
| Code folding | ✅ | ✅ | ✅ |
| Rename symbol, refactorings | 🟡 rename ⇧F6, places checked by Claude, previewed | ✅ (language server) | ✅ |
| Format document | — the repo's own scripts | ✅ | ✅ |
| Snippets and live templates | — | ✅ | ✅ |
| Rendered markdown beside the source | ✅ | ✅ | ✅ |

### Navigation and search

| | initd | VS Code | JetBrains IDEs |
|---|---|---|---|
| Search everywhere (files, symbols, commands, text) | ✅ ⌘K, ⇧⇧ | ✅ | ✅ |
| Find and replace in files, with preview and undo | ✅ | ✅ | ✅ |
| Go to declaration | 🟡 index, no type resolution | ✅ | ✅ |
| Find usages | 🟡 whole-word search | ✅ | ✅ |
| Go to symbol in file and project | ✅ | ✅ | ✅ |
| Recent files and recent locations | ✅ | 🟡 recent files | ✅ |
| Outline and breadcrumbs | ✅ | ✅ | ✅ |
| Type hierarchy, call hierarchy | — | ✅ | ✅ |

### Running, errors and git

| | initd | VS Code | JetBrains IDEs |
|---|---|---|---|
| Run configurations, a tab per run, Stop per run | ✅ | 🟡 tasks | ✅ |
| `file:line` in output is a link | ✅ | ✅ | ✅ |
| Errors from a run in the editor and Problems | ✅ | ✅ problem matchers | ✅ |
| Live errors as you type | — errors from runs instead | ✅ | ✅ |
| Debugger | — | ✅ | ✅ |
| Terminal | ❌ Run output available | ✅ | ✅ |
| Change marks in the gutter, revert a change | ✅ | ✅ | ✅ |
| Blame in the gutter | ✅ | 🟡 | ✅ |
| A file's history: each commit's change, any two compared | ✅ | 🟡 timeline | ✅ |
| Commit, branches, pull requests | ✅ | 🟡 | ✅ |
| Three-way merge conflict view | ✅ with Ask Claude | ✅ | ✅ |
| Local history | ✅ Claude's edits included | 🟡 timeline | ✅ |

### The app

| | initd | VS Code | JetBrains IDEs |
|---|---|---|---|
| Native macOS (no Electron, no JVM) | ✅ | ❌ | ❌ |
| Customisable shortcuts | ✅ | ✅ | ✅ |
| Extensions | — | ✅ | ✅ |
| Remote and SSH development | — | ✅ | ✅ |
| Windows and Linux | — | ✅ | ✅ |

## Building the legacy Swift editor

The [Swift project](../project.yml) targets macOS 14.4 or newer. The build script requires Xcode and [XcodeGen](https://github.com/yonaskolb/XcodeGen) (`brew install xcodegen`). Editing works without a provider. Connect [Claude Code](https://code.claude.com/docs/en/setup) or [Codex CLI](https://learn.chatgpt.com/docs/codex/cli) for chat and both for Council.

```bash
zsh scripts/build-swift-legacy.sh            # Debug build
zsh scripts/build-swift-legacy.sh test       # unit tests
zsh scripts/build-swift-legacy.sh release    # Release build
```

The Debug build (`dev.initd.app.debug`) keeps its data in `~/Library/Application Support/initd-debug`. The Swift Release build uses `~/Library/Application Support/initd`. Both are separate from the [Rust data directory](manual/data.md#local-data).

See the [source map](../CLAUDE.md#legacy-swift-editor) and [Swift launch options](../scripts/LAUNCH_OPTIONS.md) for background screenshots and recorded conversations.
