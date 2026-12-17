# Legacy Swift editor launch options

Build the AppKit editor with `zsh scripts/build-swift-legacy.sh`. For the shared Rust app, see the [desktop guide](../README.md).

Every `-open` launch action and launch option, by area, for screenshots and checks without a model. Chain actions with `;`. Launch only through `scripts/shot.sh` (see CLAUDE.md's Commands).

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
