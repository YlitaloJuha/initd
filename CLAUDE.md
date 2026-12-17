# initd

macOS and Windows build the same Rust app in `src/`. Start with [README.md](README.md)
for setup, provider protocols and scope. Use `sh scripts/build.sh` for a debug build and
`sh scripts/build.sh test` for the regular tests. On macOS, `sh scripts/build.sh release`
packages `build/rust/initd Rust.app` and its ZIP. Only run `sh scripts/build.sh install`
when the user requests installation to `/Applications/initd Rust.app`.

Check the Rust code with `cargo fmt --check`, `cargo clippy --locked
--all-targets -- -D warnings` and `cargo test --locked`. The offscreen Rust previews are a test
target and never launch a window or contact a model. Keep the two providers equal, ordinary
prompts literal except for macros the user writes and enables, and all Duet changes inside
the temporary copies until explicit acceptance. The dark swatches and language tiles live
in `src/ui/theme.rs`, the Glim artwork in `src/ui/art.rs` and the shared icons in
`assets/initd.iconset/`. Retain the black canvas, blue focus,
compact tool strips, centre editor and chat composer when adding controls. Compare previews
at small and large sizes using `sh scripts/check-rust.sh --previews`. See the Rust guide for
the matching Swift demo, Windows checks and optional provider probes.

## Legacy Swift editor

The following sections cover the [legacy Swift editor](docs/macos-editor.md) in `Sources/`.

A native macOS editor built with AppKit and SwiftUI. The session root is a folder on disk and can
contain zero or many Git repositories. Files, splits, unsaved text and the folder conversation survive
a change of active repository. Git commands use the nearest owning repository. Keep editing responsive
on large files. See [CHECKLIST.md](CHECKLIST.md) for the current pass.

## Principles: decide by these

1. Each piece of information lives in one place.
2. Summaries before detail.
3. Quiet until something needs you.
4. Fast and light: native AppKit and SwiftUI, nothing blocks the main thread, no web views for interface.
5. The editor stays in the centre. Files is on the left, Chat with its session tabs, Pins or Browser on
   the right, and Run output below. Use Theme tokens for the T3 Code black appearance and the light
   appearance. The frame is opaque and focus uses blue. Respect Reduce Motion.
6. Deterministic where it can be: rules that must hold are code (for example `GitPolicy`), not prompt text.

## Map

| Path | What lives there |
| --- | --- |
| `Sources/App` | Window, menus, settings, Cmd-K palette, launch options. The IDE frame: `MainToolbar.swift` (repo, branch, search everywhere, run widgets), `ToolWindows.swift` (strips, panel hosts, run output), `MainWindowController+ToolWindows.swift` (which tool window shows, ⇧⇧, the run widget; the rules are `Core/ToolWindowLayout.swift`), `MainAreaViewController.swift` (the centre island with the session tabs and the conversation, the editor tool window, and the window's root). Design values: `Tokens.swift` (spacing, sizes, type, motion; read the guide at its top), `Theme.swift` (colours), `Components.swift` (flat buttons, badges, headers, rows, empty states), `Icons.swift` (our line icons; drawings in `Core/IconArt.swift`), `Tooltip.swift` (`.tip(text, action:)`: tooltips with the shortcut as keycaps), `BlockLayoutManager.swift` (bands and blocks in text views). Settings ▸ Keymap: `KeymapPane.swift`, and `KeymapStore.swift`, which reads every main-menu command at launch and lays the user's shortcuts over the menu bar (rules, conflicts and saving in `Core/Keymap.swift`) |
| `Sources/Claude` | `ClaudeSession`: the long-lived CLI process. Every line it prints is parsed by `StreamParser` (in `Sources/Core`) into a `StreamEvent`; `Shell.run`. Every session also gets initd's own tools over MCP (`mcp__initd__*`: open files with unsaved edits, scripts, runs in the Run window, repo checks): the server is `App/InitdToolServer.swift` (localhost, a token per session), the answers `App/MainWindowController+InitdTools.swift`, the tools, what asks first and the protocol `Core/InitdTools.swift` and `Core/MCPServing.swift` |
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
  or one-off button styles in views. The blue accent is only for Claude and for what needs the user.
- **Menu item enabling** is decided in one place: `validateMenuItem` in `MainWindowController+Git.swift`. Extend it.
  A disabled menu item still swallows its key, so a shortcut that also means something in text fields (⌘⌫, ⌥⇧↑) is
  attached only while the code editor has the keyboard (see `MainMenu`). Settings ▸ Keymap shows every shortcut; check
  it for a clash before taking keys.
- **Launch actions** (`-open "name:argument;name"`) are how a state gets shown for a screenshot. Add a `case` to your
  area's `…LaunchAction` function; several can be chained with `;`. `-windowSize 1100x720` sets the window size.

## Commands

```bash
zsh scripts/build-swift-legacy.sh            # Debug build (runs xcodegen first)
zsh scripts/build-swift-legacy.sh test       # unit tests
scripts/shot.sh /tmp/x 4 -repo demo -sidebar files     # launch in the background on a fixture workspace, save /tmp/x-1.png, quit
KEEP=1 scripts/shot.sh /tmp/x 4 -repo demo            # same, but leaves the app running and prints its pid
swift scripts/press.swift <pid> "<label>"              # press a control by its accessibility label (--list shows them)
scripts/snap.sh <pid> /tmp/y                           # picture the running app again (windows and floating panels)
scripts/fixture.sh <dir>    # (re)create the fixture workspace: a demo repo with branches and changes, and a plc-line repo

# A conversation without a model: the fake CLI plays a recorded stream (scripts/fixtures/stream/*.jsonl)
scripts/shot.sh /tmp/x 6 -repo demo -claudeExecutable "$PWD/scripts/fake-claude.sh" \
  -fakeStream "$PWD/scripts/fixtures/stream/tool-error.jsonl" -initialPrompt "Run the tests"
```

Every other launch option and `-open` action (conversations, sessions, pull requests, branches, diffs, Find in Files, blame,
keymap, run problems, editor groups, history, local history, navigation, folding, merge, rename) is in
`scripts/LAUNCH_OPTIONS.md`. Search it for your area before taking a screenshot of it.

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
