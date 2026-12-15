# initd

A native macOS text editor for ordinary files and folders that span several Git repositories.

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
- **Review what changed.** Inspect the diff, accept or revert a hunk, or rewind a turn’s files.
- **Edit with Claude (⌘I).** Select lines, say what to change, and the proposal appears in place as a diff you accept
  or reject.
- **A real editor:**
  - several carets (⌥-click, ⌃G, ⌥-drag);
  - line commands (⌘/, ⌘D, ⌘⌫, ⌥⇧↑ ↓);
  - auto-closed brackets and quotes;
  - find and replace in files (⇧⌘F, ⇧⌘R);
  - go to declaration (⌘B), find usages (⌥F7), symbols (⌥⌘O), recent files (⌘E);
  - rename (⇧F6): every place with the name is found, Claude says which ones are really the same symbol, and you
    tick through them as changes before anything is written;
  - a split editor (⌘\);
  - blame in the gutter;
  - change marks you can revert.
- **Runs and problems.** Scripts run in the Run window, a tab per run, and Stop ends that run's whole process tree.
  `file:line` in output and in the conversation is a link. Errors from a run show in the editor and in Problems (F2).
  A run's localhost server opens in the side browser.
- **Git.** The branch menu and Commit panel operate on one working copy at a time.
- **Claude knows initd.** Every session gets initd's own tools over MCP. With them Claude can:
  - see what you have open (unsaved edits, the cursor and the selection);
  - run scripts in the Run window and read their output;
  - open files for you;
  - read the repo checks.

## initd, VS Code and JetBrains IDEs

✅ built in · 🟡 partly · ❌ not yet · — not planned (on purpose)

VS Code and JetBrains are compared out of the box, without extensions. Many gaps in VS Code are filled by extensions.

### Agent

| | initd | VS Code | JetBrains IDEs |
|---|---|---|---|
| Agent conversation as the main view | Optional right panel | 🟡 chat side panel | 🟡 AI chat tool window (Air: ✅) |
| Several agent sessions as tabs, across repos | ✅ | 🟡 | 🟡 |
| A session on its own branch (worktree) | ✅ | 🟡 | 🟡 |
| Sessions from other apps, watched | Parked | ❌ | ❌ |
| Inline edit on a selection, shown as a diff | ✅ ⌘I | ✅ ⌘I | ✅ |
| Accept or revert each change Claude made | ✅ | ✅ | ✅ |
| Rewind a turn's file changes | ✅ | ✅ | 🟡 |
| Agent sees open files, unsaved edits and selection | ✅ | ✅ | ✅ |
| Agent runs scripts in a visible Run window | ✅ | 🟡 terminal | 🟡 |
| Git rules enforced in code, not prompt | ✅ | ❌ | ❌ |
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

## Building

The standard build uses macOS, Xcode and [XcodeGen](https://github.com/yonaskolb/XcodeGen) (`brew install xcodegen`).
Install and sign in to [Claude Code](https://docs.claude.com/en/docs/claude-code) to use the assistant.
The editor works independently. See the [implementation checklist](CHECKLIST.md) for scope and verification.

```bash
scripts/build.sh            # Debug build
scripts/build.sh test       # unit tests
scripts/build.sh release    # Release build
```

The Debug build is its own app (`dev.initd.app.debug`) with its own settings, so it never touches an installed copy.
`CLAUDE.md` describes how the code is laid out and the rules for working on it.
