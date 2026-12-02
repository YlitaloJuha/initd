# initd

A native macOS app: a lightning-fast agentic coding text editor on the Claude Code CLI, across all of a developer's
repos. Claude does most of the writing and the conversation stays the centre, but the editor is a real one: several
carets, line commands, brackets, find and replace in files, go to declaration and usages from a symbol index of our
own, a split editor, blame, Edit with Claude on a selection, and accept or revert per change. It stays an editor, not
an IDE: no language servers, no completion popups (Claude writes), no debugger, no extensions and no terminal
emulator (runs go to the Run window). Speed is a feature: anything that cannot keep a keystroke well under a frame on
a large file does not ship.

## Principles: decide by these

1. Each piece of information lives in one place.
2. Summaries before detail.
3. Quiet until something needs you.
4. Fast and light: native AppKit and SwiftUI, nothing blocks the main thread, no web views for interface.
5. It looks like JetBrains Air: the conversation is the centre, with its sessions as tabs above it and code opening on
   the right when you open a file. A main toolbar (repo, branch, search everywhere, run) and tool-window strips sit on a
   grey frame a step lighter than the rounded islands, with Darcula syntax colours. Colours come only from `Theme`;
   the only translucency is the window's frame, frosted glass as in the JetBrains IDEs (`FrostedFrame`; solid with Reduce
   Transparency), and the islands stay solid; no system accent. The blue accent is reserved for Claude and for things that need the user (links
   are a cyan-blue so they never read as it). Glim, the mascot, acts out what Claude is doing; motion says something
   happened or is happening, never decoration, and Reduce Motion stills it.
6. Deterministic where it can be: rules that must hold are code (for example `GitPolicy`), not prompt text.

## Map

| Path | What lives there |
| --- | --- |
| `Sources/App` | Window, menus, settings, Cmd-K palette, launch options. The IDE frame: `MainToolbar.swift` (repo, branch, search everywhere, run widgets), `ToolWindows.swift` (strips, panel hosts, run output), `MainWindowController+ToolWindows.swift` (which tool window shows, ⇧⇧, the run widget; the rules are `Core/ToolWindowLayout.swift`), `MainAreaViewController.swift` (the centre island with the session tabs and the conversation, the editor tool window, and the window's root). Design values: `Tokens.swift` (spacing, sizes, type, motion; read the guide at its top), `Theme.swift` (colours), `Components.swift` (flat buttons, badges, headers, rows, empty states), `Icons.swift` (our line icons; drawings in `Core/IconArt.swift`), `Tooltip.swift` (`.tip(text, action:)`: tooltips with the shortcut as keycaps), `BlockLayoutManager.swift` (bands and blocks in text views). Settings ▸ Keymap: `KeymapPane.swift`, and `KeymapStore.swift`, which reads every main-menu command at launch and lays the user's shortcuts over the menu bar (rules, conflicts and saving in `Core/Keymap.swift`) |
| `Sources/Claude` | `ClaudeSession`: the long-lived CLI process. Every line it prints is parsed by `StreamParser` (in `Sources/Core`) into a `StreamEvent`; `Shell.run`. Every session also gets initd's own tools over MCP (`mcp__initd__*`: open files with unsaved edits, scripts, runs in the Run window, repo checks): the server is `App/InitdToolServer.swift` (localhost, a token per session), the answers `App/MainWindowController+InitdTools.swift`, the tools, what asks first and the protocol `Core/InitdTools.swift` and `Core/MCPServing.swift` |
| `Sources/Chat` | Conversation view, composer, markdown rendering, permission bar, sessions (`SessionIndex`; their tabs above the conversation, `SessionTabStrip`, the reader's tab strip with a state mark per tab; which sessions are tabs, their order, marks and tooltips in `Core/SessionTabs.swift`; records and storage in `Core/SessionRecord.swift`, `SessionStore.swift`). The Agent Sessions tool window (`SessionsPanel`; actions in `MainWindowController+SessionTree.swift`) is the overview of every session by project; its grouping, order, age and cost text and each session's changed files (`SessionChanges`, kept on the record after each turn) are `Core/SessionTree.swift` |
| `Sources/Files` | File tree, run / run-with-parameters (`Runner.swift`; the Run tool window has a tab per run and Stop ends that run with its child processes, `Core/ProcessTree.swift`), changes list, file and diff viewer, light editing (`EditBuffer`: a tab's text, undo and unsaved state; `ReaderViewController+Editing`: save, unsaved prompts, the changed-on-disk bar), the editor's text view (`CodeTextView`: several carets, auto-closed brackets and quotes, the matching bracket, the Edit menu's line commands; their menu items and launch actions `App/MainWindowController+CodeEditing.swift`), syntax colours. Find in Files (⇧⌘F, ⇧⌘R; a left tool window): `FindInFilesPanel`, `FindInFilesModel` (git grep streamed off the main thread; Replace goes through the editor's buffers and `SaveCheck`, with an Undo: `MultiFileEdit`, which Rename shares), rules in `Core/FindInFiles.swift`. View ▸ Git Blame: `ReaderBlame` (git off the main thread), `BlameGutter.swift` (the gutter's column, popover and click), parsing in `Core/FileBlame.swift`. Editor groups (`EditorGroups.swift`: Split Right, a second `ReaderViewController` whose tabs are saved under `reader.right:`, one `EditBuffer` per file shared through `SharedEditing`, focus follows the click). Places in output as links (`OutputLinks.swift`; what counts as a place is `Core/FileLocations.swift`), run problems in the editor (`FileViewController+Problems`, `ReaderViewController+Problems`: wavy lines and gutter marks as layout-manager temporary attributes, F2 / ⇧F2). Edit with Claude (⌘I; `FileViewController+InlineEdit.swift`, `InlineEditBar.swift`; the call and proposal are `Core/InlineEdit.swift`, a one-shot call), the change peek on a gutter mark or F7 with Revert (`HunkPeek.swift`; the marks follow edits, `Core/LineHunks.swift`), the review's Accept and Revert per hunk (`ReaderViewController+Hunks.swift`; written back through the save rules, `Core/HunkRevert.swift`), and room between lines for such views (`TextZones.swift`). Code folding (View ▸ Folding, ⌥⌘[ ⌥⌘]; chevrons in the gutter on hover): `CodeFolding.swift` (display only: the layout manager hides a fold's glyphs as it makes them and draws its placeholder, `FoldingLayoutManager`; the gutter's chevrons), regions and rules `Core/FoldRegions.swift`, the commands `App/MainWindowController+Folding.swift`. Folds are kept per file between launches, as JetBrains IDEs keep them (`CodeFolding.store`: folds.json in Application Support, the latest 300 files, worked out off the main thread): the same text gets them back before it is drawn; a text changed since gets back those found again by their first line and the lines around it, and drops the rest rather than fold the wrong block (`Core/SavedFolds.swift`) |
| Code navigation | No language server: a ctags-style index, Sublime Text's way. `Core/CodeSymbols.swift` reads declarations (a byte scanner per language for Swift, TypeScript/JavaScript, Python, Go, Rust; the outline's rules for the rest), `Core/SymbolIndex.swift` (one index per repo, rebuilt in the background reading only changed files; `DefinitionRanking` chooses among same-named declarations), `Core/SymbolIndexArchive.swift` (each repo's index saved between launches in Application Support's `SymbolIndex`: our own format, at most 64 MB a repo and 256 MB in all, used at once and then checked against every file's size and date; raise `CodeSymbols.version` when the scanner reads differently), `Core/Usages.swift` (whole-word `git grep`, grouped, declarations first; `CodeWords`), `Core/RecentPlaces.swift` (⇧⌘E, ⌘E). The commands, launch actions and index wiring are `App/MainWindowController+Navigation.swift` (Go menu: ⌘B/F12/⌘-click, ⌥F7, ⌥⌘F7, ⌥⌘↓↑, ⌥⌘O, ⌘E, ⇧⌘E); `Files/DefinitionLinks.swift` (⌘-hover underline, ⌘-click), `App/UsagesPanel.swift` (the Usages tool window, below), `App/QuickList.swift` (the small floating list: recent files and places, the choice of declaration, show usages), `App/PaletteSymbols.swift` (the repo's symbols in ⌘K's `@` and in search everywhere). Refactor ▸ Rename… (⇧F6): `Core/Rename.swift` (every whole-word place found by `git grep` and the open buffers; `RenameScope`, when the places settle it without Claude: one place, or a local used only in its own block; `RenameJudge`, one one-shot call that names the places that are not the symbol, cached by content; `RenameName`, the new name's checks), `App/RenameModel.swift`, `App/RenameField.swift` (the field under the name), `App/RenamePanel.swift` (the preview in the Usages tool window: each place as its change, with a tick box and Claude's reason), `App/MainWindowController+Rename.swift`; written by `Files/MultiFileEdit.swift`, shared with Replace in Files |
| Local history | JetBrains' Local History: every version of a file kept privately between commits (saves, Claude's edits and turns, changes from outside seen by the editor's watcher, Replace in Files, reverts). Rules, store and words `Core/LocalHistory.swift` (`LocalVersion`, `LocalHistoryStore`: blobs named by SHA-256, LZFSE, shared by every repo, and an append-only log per repo in Application Support's `LocalHistory`; the last 5 days each file changed on (30 at most), 100 versions a file, 200 MB in all, nothing over 1 MB or binary). Recording off the main thread `Files/LocalHistoryRecorder.swift`; reverting into an open tab `Files/ReaderViewController+LocalHistory.swift`; the History tool window's local rows and Recent changes `App/HistoryPanel.swift`, `App/MainWindowController+LocalHistory.swift` (View ▸ Recent Changes); a version's diff is `DiffSubject.local` |
| Merge conflicts | JetBrains' Merge dialog as an editor tab (`ReaderTab.Kind.merge`): yours, the result (editable, starting as the base) and theirs. `Core/ThreeWayMerge.swift` (the chunks as git merges them, a chunk's status read from its lines, `MergeTracking` keeps chunks in place while the result is edited, `MergeScroll` scrolls the columns together), `Core/MergeConflicts.swift` (`ConflictedFile` from `git status`, `MergeOperation` from the git folder and what is left to do, conflict markers in and out), `Core/MergeResolve.swift` (Ask Claude: one one-shot call, its answers shown to accept). `Files/MergeSession.swift` (the stages, the result's `EditBuffer`, accepts as undoable edits, writing through the save rules), `Files/MergeView.swift` (the columns, the curves and arrows in the gaps, the bars), `Files/MergeConflictsSection.swift` (Merge conflicts in the Commit tool window; conflicted files are kept out of Changes), `Files/ReaderViewController+Conflicts.swift` (the bar above a conflicted file), `App/MainWindowController+Merge.swift` (opening, Mark resolved's `git add`, launch actions). Nothing commits or continues a merge or rebase |
| `Sources/Core` | Rules and parsing that need only Foundation (no AppKit, no SwiftUI), compiled by the tests: `GitPolicy` (what runs without asking), `OneShot` (the only way to make a one-shot model call: isolated, schema-checked, cached by content), `Push`, `StreamParser` / `StreamEvent` (everything the CLI says, as typed events), `Swatch` and `Contrast` (colour values and their contrast tests), `SessionPrompt` (what initd appends to a session's prompt: the git policy or the read-only notice; a repo's own instructions stay in its `CLAUDE.md`), `CommitMessageCheck` (commit messages are reworded once when they break the summary rule), `HealthChecks` (repo checks), `SessionWorktree` (branch sessions), editing rules (`TextFileFormat` keeps a file's encoding and line endings, `DiskChange` and `SaveCheck` never let a disk change and unsaved edits overwrite each other, `FileSave`, `IndentStyle`, `SyntaxRepaint`), editing commands (`TextChanges`: carets and changes; `MultiCaret`: typing, deleting and moving at every caret, occurrences, columns; `BracketPairs`; `LineComments`; `LineEdits`: duplicate, delete, move, indent). Put logic here so it can be tested |
| `Sources/Git` | Branch menu, summaries cache |
| `Sources/Workspace` | Repo scan, the left tool window (Agent Sessions, Project, Commit, Branches, Pull Requests), first launch |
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
scripts/build.sh            # Debug build (runs xcodegen first)
scripts/build.sh test       # unit tests
scripts/shot.sh /tmp/x 4 -repo demo -sidebar files     # launch in the background on a fixture workspace, save /tmp/x-1.png, quit
KEEP=1 scripts/shot.sh /tmp/x 4 -repo demo            # same, but leaves the app running and prints its pid
swift scripts/press.swift <pid> "<label>"              # press a control by its accessibility label (--list shows them)
scripts/snap.sh <pid> /tmp/y                           # picture the running app again (windows and floating panels)
scripts/fixture.sh <dir>    # (re)create the fixture workspace: a demo repo with branches and changes, and a plc-line repo

# A conversation without a model: the fake CLI plays a recorded stream (scripts/fixtures/stream/*.jsonl)
scripts/shot.sh /tmp/x 6 -repo demo -claudeExecutable "$PWD/scripts/fake-claude.sh" \
  -fakeStream "$PWD/scripts/fixtures/stream/tool-error.jsonl" -initialPrompt "Run the tests"
```

More launch options for conversations: `-fakeLog <file>` (what the app wrote to the fake CLI), `-traceFile <file>` (every raw
line in both directions), `-open "send:<text>"` (a second message), `-open newSession`. Turn review as a story without a model:
`-reviewStoryFixture "$PWD/scripts/fixtures/review-story.json"` with the `turn-review.jsonl` stream and `-open "review:turn"`
(then `reviewby:file`, `reviewunfold:chapter-2`); use a fresh `INITD_WS`, since the fake turn edits the fixture repo.
Questions and plans are rows in the conversation: `-open question` or `-open plan`, then `answerquery:1,3,send[|<seconds>]`
(numbers pick, `other=…`, `send`, `skip`, `approve`, `keep=…`, `words=…` a message from the composer) and `openquery`.
While the display sleeps, `snapshot:<seconds>|<file.png>` draws the window instead of `shot.sh`'s screen picture.
The composer's + menu: `plusmenu` (open) or `plusmenu:<file>` (as text), `pluscommands[:skills]` (that submenu on its own),
`plusattach:<path>[,<path>]`, `pluspin:<path>`, `mention[:<text>]` (an `@` and the file list). Slash commands initd answers
itself (per agent, `Sources/Core/SlashCommands.swift`) need no CLI: `-open "send:/permissions;send:/status"`.
First launch: `-noWorkspace YES`. Repo checks: `-open problems` (or `problems:<repo>`, for example `plc-line`). Sessions
are tabs above the conversation: `-open sessions` (a made-up list: a split-off session, one on its own branch, a read-only
one, two put aside), `tabneeds:unread,working,-,permission,failed` (puts the tabs in those states, in tab order; `-` leaves
one), `earlier` (opens the menu at the end of the tabs: open and put-aside sessions; `earlier:<file>` writes it as text),
`tabreport:<file>[|<seconds>]` (the tabs, their marks and tooltips as text), `tabmenu:<n>|<file>` (a tab's right-click menu
as text), `selecttab:<n>` and `closetab:<n>` (a tab clicked, or its ✕), `repomenu:<file>` (the repo menu as text),
`sessionsheet` (the new-session sheet), `splitoff`, `startsession:<branch>|<message>` (starts one as the sheet would: a
worktree in `.claude/worktrees/` when a branch is named).
Pull requests without GitHub: `-prFixture YES` (the fixture's lists and one pull request in full; nothing is ever published),
then `-open "tool:pullRequests"`, `prfilter:<open|merged|closed|mine|review>`, `prsearch:<text>`, `pr:demo#12` (its details as
a tab in the editor; the tool window keeps the list), `prfile:<name>` (its diff in another editor tab), `prconversation`,
`prreview:<text>`, `prcreate`, `prdraft` (✦ Write with Claude, a recorded answer).
Branches: `-open "tool:branches"`, then `branchfilter:<text>`, `branchaction:<branch>|<checkout|new=…|commits|compare|rename=…|
delete|delete=go|delete=force|push|update|select>`, `branchnew[:<name>]`, `branchfetch`, `branchreport:<file>`, `branchworking`
(as if Claude were working in the repo). Diffs of a revision in the editor (read-only; what is compared is `Sources/Core/DiffSubject.swift`):
`branchaction:origin/fix/cart-rounding|commitfile=1:src/cart.ts` (a commit's file against its parent; `commit=<hash or n>`
only folds its files out) and `branchaction:main|comparefile=README.md` (a branch's file against the current branch).
Every diff shows the whole file with long unchanged runs folded (rows and folds: `Sources/Core/DiffLayout.swift`); `diffnext[:<n>]` and
`diffprev` press F7 and ⇧F7, `diffunfold` (or `diffunfold:off`) presses Expand all, once the diff in front has loaded.
Agent Sessions (the left tool window of every session, by project): `tool:sessions` (⌘8), then `sessionunfold:<n>` (the n-th
session's chevron), `sessionclick:<n>`, `sessionfile:<n>|<k>` (its k-th changed file: the session's diff in the editor),
`sessionsearch:<text>`, `sessiontree:<file>` (the tree as text) and `sessiontip:<n>[|<file.png>]` (the n-th session's popover).
With `-open sessions` the cart session has the demo repo's real uncommitted changes and another repo gets one session; each
launch replaces the samples of the one before.
Other apps' sessions (the Claude app's Code tab, `claude` in a terminal) are listed under each project, watched only: initd
never resumes or writes to them (rules and parsing `Core/ObservedSessions.swift`, processes `Core/ClaudeProcesses.swift`, the
look every 5 s `Chat/ObservedSessionsModel.swift`, the read-only transcript tab `Chat/ObservedTranscriptView.swift`). Without
a real other app: `-observedFixture "$PWD/scripts/fixtures/observed"` (its `/Users/dev/demo` sessions land in the demo repo,
the newest working), then `observedclick:<n>` (its transcript in the editor) and `observedtip:<n>[|<file.png>]`.
The agentic editor without a model: `-inlineEditFixture "$PWD/scripts/fixtures/inline-edit.json"` (a recorded answer for
`src/api.ts:7-11`; `-inlineEditFixtureDelay <seconds>` holds Glim's writing), then `inlineedit:<file>:<from>-<to>[|<instruction>]`
(selects the lines and presses ⌘I; with an instruction, sends it), `inlineaccept`, `inlinereject`, `inlineretry`, `inlinesend:<text>`
(a follow-up) and `inlinereport:<file>[|<seconds>]`. A file's changes against the last commit: `hunkpeek:<n>` (its n-th gutter mark
clicked), `hunkrevert:<n>`, `hunknext` (F7). The review's hunks: `hunkreview:uncommitted` (opens it at once), `reviewaccept:<n>`, `reviewrevert:<n>`.
Tool windows: `tool:<name>` (sessions, files, changes, branches, pullRequests, editor, pins, browser, run, problems), `hidetool:<left|right|bottom>`,
`toolsizes:<left width>,<right share>,<bottom height>` (drags the dividers), `toolkey:<digit>` (⌘ and a digit through the main menu;
⌘1 Project, ⌘0 Commit, ⌘9 Branches, ⌘4 Run, ⌘6 Problems, ⌘2 Pins, ⌘3 Editor, ⌘5 Browser, ⌘7 Pull Requests, ⌘8 Agent Sessions). The layout, the
split sizes and each repo's run configurations are saved and restored on the next launch; runs with `-windowSize` neither read nor write them.
`searchfield` and `doubleshift` (open the palette as the toolbar field and ⇧⇧ do), `runwidget` (its ▶), `runmenu:<file>`
and `framereport:<file>` (the run menu and the islands' frames as text). Pictures of things a screenshot can't catch:
`iconsheet:<file.png>` (every icon), `tipsheet:<file.png>` (tooltips with their keycaps), `popsheet:<file.png>` (detail
popovers), `intentsheet:<file.png>` (each intent's motion, frame by frame), `tiplive:<file.png>` (the status bar's sync
popover shown for real and filled in from git), `tipload:<file>` (the git-loaded popovers as text). `intentpress:<intent>[|fail]`
plays a press (or the failure shake); with `-intentSlow 40` the motion is slow enough for `shot.sh` to catch it. Fixtures are real recorded lines
with paths rewritten to `/Users/dev`; a test fails if one contains another home path.
Find in Files (each waits for the search before it): `findinfiles:<text>`, `findoptions:case,word,regex`, `findmask:<globs>`,
`replaceinfiles:<text>|<replacement>` (the preview), `findselect:<n>`, `findopen`, `findreplace:all|ask|file=<path>`, `findundo`,
`findwait:<seconds>` and `findreport:<file>`; Replace changes the fixture, so use a fresh `INITD_WS`. Git Blame: `blame` (or `blame:off`),
`blametip:<line>[|<file.png>]`, `blameclick:<line>`, `blamereport:<file>`. The editor's right-click menu (`Files/CodeContextMenu.swift`: the main menu's own commands,
copied with their keys): `editormenu:<line>:<col>|<file>` writes it as text, as if clicked there. Keymap: `settings:keymap`, then `keymapsearch:<text>`,
`keymaprecord:<title>`, `keymappress:<title>|<keys>` (`shift+cmd+f`), `keymapreplace`, `keymapcancel`, `keymapreset:<title>|all`,
`keymapreport:<file>`, `settingssnapshot:[<seconds>|]<file.png>` (the Settings window drawn while the display sleeps); runs with
`-windowSize` neither read nor write the saved shortcuts.
Places in files and run problems (`MainWindowController+RunProblems.swift`): `run:scripts/check.sh` runs the fixture's failing
check (TypeScript, Swift, Python, Node and pytest output naming real lines), then `runlink:<n>[|<seconds>]` (follow the n-th link
in the Run output), `runreport:<file>[|<seconds>]` (the output with its links as text), `problemnext[:<n>]` / `problemprev` (F2 /
⇧F2 in the file in front), `problemtip:<line>[|<file.png>]` (the popover of a line's gutter mark; the file is the popover drawn,
since panels are not in window pictures), `problemsreport:<file>[|<seconds>]` (the problems per run and the marks in the file in
front). Editor groups (`MainWindowController+EditorGroups.swift`): `split:<path>` (open and Split Right), `movetabgroup:<right|left>`,
`focusgroup:<left|right>`, `closegroup`, `groupreport:<file>[|<seconds>]` (both groups' tabs, the focus, one buffer or two).
A file's history (View ▸ Show File History, or Show History on a file's or tab's right-click; the History tool window below,
`App/HistoryPanel.swift`, `MainWindowController+History.swift`; `git log --follow` read by `Core/FileLog.swift`, two versions
compared as `DiffSubject.versions`): `filehistory:<path>`, then `historyclick:<n>` (a row's change), `historycompare:<n>` (⌘-click:
compared with the row before), `historycurrent:<n>` (Compare with Current File) and `historyreport:<file>[|<seconds>]`.
Local history (`MainWindowController+LocalHistory.swift`; use a fresh `INITD_WS`, since versions are kept in the Debug build's store
by repo folder): `localsave:<path>|<text>` (written as the editor's save would, kept as Saved; `\n` is a new line, no `;`) and
`localedit:<who>|<path>|<text>[|<minutes ago>]` (who: `claude=<title>`, `outside`, `replace=<detail>`, `revert=<detail>`) make versions; then
`localhistory:<path>` (the file's history with its local versions), `recentchanges` (View ▸ Recent Changes), `localpick:<n>` (the n-th
local version against the file now; in Recent changes the n-th file's change), `localrevert:<n>[|before]`, `localwait:<seconds>` (holds
the local actions after it) and `localreport:<file>[|<seconds>]`. A real turn with the fake CLI (`turn-review.jsonl`) is kept too.
Code navigation (each step waits for the one before it, the file and the index): `gotodef:<path>:<line>:<col>` (the caret there,
then ⌘B), `hoverlink:<line>:<col>` (the ⌘-hover underline), `usages[:<word>]` (⌥F7; `tool:usages` shows the window),
`usagenext[:<n>]`, `usageprev`, `usagesreport:<file>`, `showusages` (⌥⌘F7), `symbols:<text>` (⌥⌘O), `recent` (⌘E),
`recentlocations`, `recentchanged` (⇧⌘E, twice), `navopen:<path>:<line>` and `navtype:<text>` (visits and edits, in turn),
`quicklist:<file>` (the floating list as text), `quicktype:<text>`, `quickdown[:<n>]`, `quickreturn`, `quickclose`,
`navreport:<file>` (index size and timings; once the index has settled and been saved, whether it came from disk, the time to
the first index, the first refresh and the save), `indexbench:<folder>|<file>` (index any folder and time it, its save and load
too). The saved index is read at launch; `-symbolIndexCold YES` never reads it, to time a first launch (it is still saved). While the display
sleeps, `quicksnap:<file.png>` and `navsnap:<file.png>` draw the floating list and the window. A second declaration to choose
from: add a file defining `lineTotal` to a fresh `INITD_WS`, then `gotodef:src/components/Cart.tsx:4:52`.
Code folding (in turn with the editing steps, once the regions are found; lines from 1): `fold:<line>` and `unfold:<line>`
(the region starting there), `foldall`, `unfoldall`, `foldlevel:<n>`, `foldcommand:<fold|unfold|foldall|unfoldall|level=<n>>`
(the menu command at the caret, through its enabling), `foldhover[:off]` (every chevron, as with the pointer on the gutter),
`foldclick:<line>` (its chevron clicked), `foldplaceholder:<line>` (the placeholder clicked), `foldreport:<file>[|<seconds>]`
(regions, folds, menu, and the lines as laid out) and `foldbench:<file>`; on the fixture's huge.ts, `foldall;typebench:<file>`
times typing with every region folded. `foldopen:<path>` and `foldclose` open a file or close the tab in front in turn with
these steps (`file:` opens at once). Folds are kept between launches: fold on a fresh `INITD_WS`, then launch again on it
with only `tool:editor;foldreport:<file>` (or `foldclose;foldopen:<path>` in one launch); the report's `kept:` line says how
many folds are kept for the file and how many came back ("restored 4 of 4, same text"). Change the file between the
launches to see them found again ("restored 3 of 4, text changed since"). With `wrap:on`, a placeholder that does not fit
at a line's end hangs past the wrap edge, marked `⟦…⟧→` in the report.
Merge conflicts (`MainWindowController+Merge.swift`): with a fresh `INITD_WS` and `INITD_FIXTURE=merge` (the fixture adds
fix/cart-tax, which conflicts with the current branch in the demo repo's cart), `mergestart:fix/cart-tax` runs the merge (three
conflicts, four changes git merges itself), then `mergeconflicts` (the Commit tool window's list), `resolve:src/cart.ts` (the
merge view), `mergeaccept:<n>|left|right|both` (the n-th conflict), `mergeapplyall`, `mergenext` (F7), `mergescroll:<yours|result|theirs>|<y>`,
`mergeclaude` (with `-mergeClaudeFixture "$PWD/scripts/fixtures/merge-resolve.json"`, a recorded answer), `mergeacceptclaude`,
`mergedone[:leave]` (Mark resolved: changes not applied are applied, or left out) and `mergereport:<file>[|<seconds>]`.
Widen the editor first for a picture: `file:README.md;toolsizes:240,0.78,200;hidetool:left`.
Rename (`MainWindowController+Rename.swift`; renaming writes the fixture, so use a fresh `INITD_WS`): `rename:<path>:<line>:<col>[|<new name>]`
(the caret there and ⇧F6; with a name, typed and Return), then `renametype:<text>`, `renamesubmit`, `renameescape`,
`renametoggle:<n>` and `renamefile:<n>` (the n-th place's or file's tick box), `renameopen:<n>`, `renamestop`, `renameask`
(Check with Claude), `renameapply`, `renameundo`, `renamecancel`, `renamereport:<file>`, `renameprompt:<file>` (what Claude is
asked), `renamesnap:<file.png>` and `renamefieldsnap:<file.png>` (the window or the field, drawn while the display sleeps). Without
a model: `-renameFixture "$PWD/scripts/fixtures/rename-judge.json"` answers for `rename:src/cart.ts:1:17|lineSubtotal`
(`-renameFixtureDelay <seconds>` holds the check); `rename:src/api.ts:9:9|orders` is a local, which needs no Claude. Show the
preview's tool window first to size it: `tool:usages;toolsizes:220,0.36,380;rename:…`.

The Debug build is its own app (`dev.initd.app.debug`, data in `~/Library/Application Support/initd-debug`), so it never
shares settings or saved conversations with an installed copy.

## Rules

- **Git:** commit your work on the current branch without asking, with clear messages and no attribution or co-author
  lines. Never push, open or change pull requests, force-push, `reset --hard` or delete branches unless the user asks.
- **The installed app is the owner's working tool.** Never kill, replace or relaunch `/Applications/initd.app`.
  `scripts/build.sh install` runs only when the user asks for it.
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
