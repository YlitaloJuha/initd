# initd

macOS and Windows build the same Rust app in `src/`. Start with [README.md](README.md)
for setup, provider protocols and scope. Use `sh scripts/build.sh` for a debug build and
`sh scripts/build.sh test` for the regular tests. On macOS, `sh scripts/build.sh release`
packages `build/rust/initd Rust.app` and its ZIP. Only run `sh scripts/build.sh install`
when the user requests installation to `/Applications/initd Rust.app`.

Check the Rust code with `cargo fmt --check`, `cargo clippy --locked
--all-targets -- -D warnings` and `cargo test --locked`. The offscreen Rust previews are a test
target and never launch a window or contact a model. Keep the two providers equal, ordinary
prompts literal except for macros the user writes and enables, and isolated workflow edits in
temporary copies until explicit acceptance. The dark swatches and language tiles live
in `src/ui/theme.rs`, Flick in `assets/flick.png`, its pixel variants in `src/ui/art.rs` and the shared icons in
`assets/initd.iconset/`. Retain the black canvas, blue focus,
compact tool strips, centre editor and chat composer when adding controls. Compare previews
at small and large sizes using `sh scripts/check-rust.sh --previews`. See the Rust guide for
the matching Swift demo, Windows checks and optional provider probes.

## Rust source map

| Area | Start here |
| --- | --- |
| Sessions and prompts | [Profiles and queue batching](src/model.rs), [saved state and recovery](src/store.rs), [composer](src/ui/chat.rs) |
| Background agents | [Turn scheduling](src/engine.rs), [background jobs](src/engine/background.rs), [provider processes](src/provider/runtime.rs), [Agents panel](src/ui/agents.rs) |
| Provider events | [Claude task IDs](src/provider/claude/tasks.rs), [Codex agent turns](src/provider/codex/agents.rs), [Codex terminals](src/provider/codex/terminals.rs) |
| Local workflows | [Delegation](src/workflow.rs), [isolated copies and acceptance](src/workflow/copy.rs), [workflow panel](src/ui/workflows.rs) |
| Tests | [Fake CLI processes](scripts/fixtures/rust-providers.py), [engine tests](src/engine/tests.rs), [T3 recording replay](docs/provider-compatibility.md#replay-the-recordings) |

`sh scripts/check-rust.sh --providers` probes installed CLIs with isolated profiles and sends no prompts.
The [signed-in background agent tests](docs/manual/building.md#signed-in-background-agent-tests) use real accounts
and consume usage. Run them only when requested.

## Legacy Swift editor

The following sections cover the [legacy Swift editor](docs/macos-editor.md) in `Sources/`.

A native macOS editor built with AppKit and SwiftUI. The session root is a folder on disk and can
contain zero or many Git repositories. Files, splits, unsaved text and the folder conversation survive
a change of active repository. Git commands use the nearest owning repository. Keep editing responsive
on large files. See [CHECKLIST.md](CHECKLIST.md) for the current pass.

### Principles

1. Each piece of information lives in one place.
2. Summaries before detail.
3. Quiet until something needs you.
4. Fast and light: native AppKit and SwiftUI, nothing blocks the main thread, no web views for interface.
5. The editor stays in the centre. Files is on the left, Chat with its session tabs, Pins or Browser on
   the right, and Run output below. Use Theme tokens for the T3 Code black appearance and the light
   appearance. The frame is opaque and focus uses blue. Respect Reduce Motion.
6. Deterministic where it can be: rules that must hold are code (for example `GitPolicy`), not prompt text.

### Map

| Path | What lives there |
| --- | --- |
| `Sources/App` | `MainAreaViewController.swift` keeps the editor in the centre and hosts chat and session tabs on the right. `MainToolbar.swift`, `ToolWindows.swift` and `MainWindowController+ToolWindows.swift` handle the toolbar and panels using `Core/ToolWindowLayout.swift`. See `MainWindowController+Sessions.swift` and `MainWindowController+SessionTree.swift` for session actions. |
| Swift controls | `Tokens.swift` for spacing, sizes, type and motion, `Theme.swift` for colours, `Components.swift` for common views, `Icons.swift` and `Core/IconArt.swift` for line icons, `Tooltip.swift` for shortcuts and `BlockLayoutManager.swift` for text blocks. `KeymapPane.swift` and `KeymapStore.swift` apply the rules in `Core/Keymap.swift` to the main menu. |
| `Sources/Claude` | `ProviderAccounts.swift` and `Chat/ProviderSetup.swift` handle both accounts. `ClaudeSession.swift` keeps a CLI process open and parses events with `Core/StreamParser.swift`. `CodexSession.swift` launches app-server per turn using `Core/CodexProtocol.swift`. See `Core/ChatProvider.swift`, `Core/ChatGuidance.swift` and `CouncilReview.swift` for provider choice, folder rules and second opinions. |
| Swift editor tools | `App/InitdToolServer.swift` serves MCP on localhost with a session token. `App/MainWindowController+InitdTools.swift` checks what the user shared for this message before exposing editor content. `Core/InitdTools.swift` and `Core/MCPServing.swift` define the tools and protocol. Codex receives the read-only tool set. |
| `Sources/Chat` | Conversation view, composer, markdown rendering, permission bar, sessions (`SessionIndex`; their tabs above the conversation, `SessionTabStrip`, the reader's tab strip with a state mark per tab; which sessions are tabs, their order, marks and tooltips in `Core/SessionTabs.swift`; records and storage in `Core/SessionRecord.swift`, `SessionStore.swift`). The Agent Sessions tool window (`SessionsPanel`; actions in `MainWindowController+SessionTree.swift`) is the overview of every session by project; its grouping, order, age and cost text and each session's changed files (`SessionChanges`, kept on the record after each turn) are `Core/SessionTree.swift` |
| `Sources/Files` | File tree, changes list, file and diff viewer. Runs: `Runner.swift` (a Run tab per run; Stop ends its child processes, `Core/ProcessTree.swift`). Editing: `EditBuffer` (a tab's text, undo, unsaved state), `ReaderViewController+Editing` (save, unsaved prompts, changed-on-disk bar), `CodeTextView` (carets, brackets, line commands; menu items `App/MainWindowController+CodeEditing.swift`), syntax colours. Find in Files: `FindInFilesPanel`, `FindInFilesModel`, `Core/FindInFiles.swift`; Replace and Rename write through `MultiFileEdit`. Blame: `ReaderBlame`, `BlameGutter.swift`, `Core/FileBlame.swift`. Split editor: `EditorGroups.swift` (one `EditBuffer` per file, `SharedEditing`). Output links: `OutputLinks.swift`, `Core/FileLocations.swift`; run problems in the editor: `…+Problems`. Edit with Claude (⌘I): `FileViewController+InlineEdit.swift`, `InlineEditBar.swift`, `Core/InlineEdit.swift`. Change peek and per-hunk Accept / Revert: `HunkPeek.swift`, `ReaderViewController+Hunks.swift`, `Core/LineHunks.swift`, `Core/HunkRevert.swift`; room between lines `TextZones.swift`. Folding: `CodeFolding.swift` (display only, `FoldingLayoutManager`), `Core/FoldRegions.swift`, `App/MainWindowController+Folding.swift`; folds kept between launches by `Core/SavedFolds.swift` (re-found by their lines, or dropped) |
| Code navigation | No language server: a ctags-style index. `Core/CodeSymbols.swift` (a scanner per language; raise `CodeSymbols.version` when it reads differently), `Core/SymbolIndex.swift` (per repo, background, changed files only; `DefinitionRanking`), `Core/SymbolIndexArchive.swift` (saved between launches, checked against each file's size and date), `Core/Usages.swift`, `Core/RecentPlaces.swift`. Commands and index wiring `App/MainWindowController+Navigation.swift`; `Files/DefinitionLinks.swift`, `App/UsagesPanel.swift`, `App/QuickList.swift`, `App/PaletteSymbols.swift`. Rename (⇧F6): `Core/Rename.swift` (`RenameScope` settles it without Claude when it can; `RenameJudge`, one cached one-shot call, otherwise), `App/RenameModel.swift`, `App/RenameField.swift`, `App/RenamePanel.swift`, `App/MainWindowController+Rename.swift` |
| Local history | JetBrains' Local History: every version of a file between commits. `Core/LocalHistory.swift` (rules, store and limits), `Files/LocalHistoryRecorder.swift` (off the main thread), `Files/ReaderViewController+LocalHistory.swift`, `App/HistoryPanel.swift`, `App/MainWindowController+LocalHistory.swift`; a version's diff is `DiffSubject.local` |
| Merge conflicts | JetBrains' Merge dialog as an editor tab (yours, result, theirs). `Core/ThreeWayMerge.swift`, `Core/MergeConflicts.swift`, `Core/MergeResolve.swift` (Ask Claude, one one-shot call), `Files/MergeSession.swift`, `Files/MergeView.swift`, `Files/MergeConflictsSection.swift`, `Files/ReaderViewController+Conflicts.swift`, `App/MainWindowController+Merge.swift`. Nothing commits or continues a merge or rebase |
| `Sources/Core` | Rules and parsing that need only Foundation (no AppKit, no SwiftUI), compiled by the tests: `GitPolicy` (what runs without asking), `OneShot` (the only way to make a one-shot model call: isolated, schema-checked, cached by content), `Push`, `StreamParser` / `StreamEvent` (everything the CLI says, as typed events), `Swatch` and `Contrast` (colour values and their contrast tests), `SessionPrompt` (what initd appends to a session's prompt: the git policy or the read-only notice; a repo's own instructions stay in its `CLAUDE.md`), `CommitMessageCheck` (commit messages are reworded once when they break the summary rule), `HealthChecks` (repo checks), `SessionWorktree` (branch sessions), editing rules (`TextFileFormat` keeps a file's encoding and line endings, `DiskChange` and `SaveCheck` never let a disk change and unsaved edits overwrite each other, `FileSave`, `IndentStyle`, `SyntaxRepaint`), editing commands (`TextChanges`: carets and changes; `MultiCaret`: typing, deleting and moving at every caret, occurrences, columns; `BracketPairs`; `LineComments`; `LineEdits`: duplicate, delete, move, indent). Put logic here so it can be tested |
| `Sources/Git` | Branch menu, summaries cache |
| `Sources/Workspace` | Repo scan, the left tool window (Files, Find in Files, Commit, Branches, Agent Sessions), first launch |
| `Sources/Health` | The repo checks' results and settings, shown in the Problems tool window (`ProblemsPanel` in `ToolWindows.swift`); above them the errors and warnings runs printed, per run configuration (`RunProblemStore`, `RunProblemsSection`; read from the output by `Core/FileLocations.swift`'s `OutputScanner`, kept by `Core/RunProblems.swift`) |
| `Sources/PullRequests`, `Sources/Pins`, `Sources/Browser` | The Pull Requests tool window (list, details, create form; actions in `MainWindowController+PullRequests.swift`, rules in `Core/PRList.swift`, `PRDetails`, `PRGit`, `PRPublish`), pinned context, side browser (a tab per page; a run's localhost server opens in a tab named after the run) |
| `Tests` | Logic tests; they compile `Sources/Core` directly, the app never launches |
| `scripts` | Build, fixture workspace, screenshots, pressing controls |
| `design-board` | Old web mock-ups. Reference only; do not build on it |

`initd.xcodeproj` is generated from `project.yml` and ignored by git. New files under `Sources/` are picked up automatically.

Conventions that keep parallel work from colliding:

- **Logic lives in `Sources/Core`** (Foundation only) with tests in `Tests/`. Views stay thin.
- **`MainWindowController` is split by area**: `MainWindowController+Chat.swift`, `+Files.swift`, `+Reader.swift`, `+Git.swift`,
  `+Overview.swift`, `+Palette.swift`, `+Problems.swift`, `+ToolWindows.swift`. Put an area's actions and its launch actions in its own file.
- **Interface values come from `Tokens`, colours from `Theme`, controls from `Components`.** No literal sizes, colours
  or one-off button styles in views. Use the theme’s blue accent for focus, active tabs and requests for attention.
- **Menu item enabling** is decided in one place: `validateMenuItem` in `MainWindowController+Git.swift`. Extend it.
  A disabled menu item still swallows its key, so a shortcut that also means something in text fields (⌘⌫, ⌥⇧↑) is
  attached only while the code editor has the keyboard (see `MainMenu`). Settings ▸ Keymap shows every shortcut; check
  it for a clash before taking keys.
- **Launch actions** (`-open "name:argument;name"`) are how a state gets shown for a screenshot. Add a `case` to your
  area's `…LaunchAction` function; several can be chained with `;`. `-windowSize 1100x720` sets the window size.

### Commands

```bash
zsh scripts/build-swift-legacy.sh            # Debug build (runs xcodegen first)
zsh scripts/build-swift-legacy.sh test       # unit tests
mkdir -p build
sample=$(mktemp -d "$PWD/build/sample-XXXXXX")
export INITD_WS="$sample/workspace"   # shot.sh creates a disposable workspace here
scripts/shot.sh "$sample/window" 4 -repo demo -sidebar files -freshConversation YES
KEEP=1 scripts/shot.sh "$sample/again" 4 -repo demo -freshConversation YES  # prints the Debug pid
```

With Accessibility permission, use `swift scripts/press.swift <pid> --list` to list accessible controls and
`swift scripts/press.swift <pid> "<label>"` to press one. `scripts/snap.sh <pid> <output-prefix>`
captures the running Debug windows. Quit that Debug process when done.

See the [Swift launch reference](scripts/LAUNCH_OPTIONS.md) for a [recorded conversation](scripts/LAUNCH_OPTIONS.md#recorded-conversations),
session tabs, tool windows, editing and Git actions. `scripts/fixture.sh` replaces its destination.
Use a fresh disposable path for checks that change files. `-initialPrompt` can use a real account
unless the selected provider is bound to a fake executable.

The Debug build is its own app (`dev.initd.app.debug`, data in `~/Library/Application Support/initd-debug`), so it never
shares settings or saved conversations with an installed copy.

## Rules

- **Git:** commit your work on the current branch without asking, with clear messages and no attribution or co-author
  lines. Never push, open or change pull requests, force-push, `reset --hard` or delete branches unless the user asks.
- **The installed app is the owner's working tool.** Never kill, replace or relaunch `/Applications/initd.app`.
  `zsh scripts/build-swift-legacy.sh install` runs only when the user asks for it.
- **Launch the app only through `scripts/shot.sh`**: it stays in the background and never takes keyboard focus.
  Never post synthetic mouse or key events.
- **Real Claude turns in tests cost money and can raise prompts:** keep them few, and always pass
  `-model haiku -ownPermissionPrompts YES`. Prefer the preview launch options (`-open permission`, `-open steps`, …).
- **Verify before you report.** Build, run the tests, and look at a screenshot of what you changed (Read the PNG).
  Say plainly what you did not verify. Partly done work is reported as partly done.
- **When a state is hard to reach in a screenshot, add a launch option** in `applyLaunchOptions` instead of guessing.
- **Change files with the Edit tool, not with shell or Python scripts.** An edit shows as a diff the owner can read and
  fails cleanly when the text is not there; a script hides the change and breaks on quoting. Scripts are for mechanical
  changes across many files, such as a rename.
- **Privacy:** nothing about the owner, their repos or this project goes into a web search or any outside request.
- **Text:** interface copy is short, plain and in sentence case; British spelling. Comments explain why, in plain words.
- **Accessibility is the test surface:** give every clickable row or icon a label and an action, so VoiceOver and
  `scripts/press.swift` can both use it.
