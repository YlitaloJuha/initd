# Legacy Swift editor launch options

Build the AppKit editor with `zsh scripts/build-swift-legacy.sh`. For the shared Rust app, see the [desktop guide](../README.md).

Use [shot.sh](shot.sh) for background screenshots of this checkout’s macOS Debug build. For the Rust app, use [offscreen previews](../docs/manual/building.md#preview-the-editor) and the [provider checks](../docs/manual/building.md#build-and-verify). The two apps have different command lines.

[Recorded conversations](#recorded-conversations) · [Sessions](#sessions) · [Tool windows](#tool-windows) · [Git](#git) · [Files and editing](#files-and-editing) · [Navigation](#navigation) · [Merge and rename](#merge-and-rename)

## First screenshot

Run from the repository root with [Xcode and XcodeGen](../docs/macos-editor.md) installed.

```sh
zsh scripts/build-swift-legacy.sh
sample=$(mktemp -d "$PWD/build/sample-XXXXXX")
export INITD_WS="$sample/workspace"
scripts/shot.sh "$sample/window" 6 -repo demo -freshConversation YES \
  -windowSize 1100x720 -prFixture YES -claudeStatus missing -codexStatus missing \
  -open "file:README.md;tool:chat;permission"
```

- **Use a disposable workspace.** If `$INITD_WS/demo` is absent, `shot.sh` runs [fixture.sh](fixture.sh), which replaces the entire destination. The fixture contains `demo` and `plc-line`. A later run with the same path keeps any edits. Choose a new sample directory to start over.
- `shot.sh` replaces any running instance of this checkout’s Debug build. It passes `-background YES -workspaceRoot "$INITD_WS"`, waits the given number of seconds, captures `window-1.png` and any other windows, then quits the process it started. `KEEP=1` leaves it running and prints its PID. See the [control and capture commands](../CLAUDE.md#commands).
- Quote the whole `-open` string. The [dispatcher](../Sources/App/MainWindowController+LaunchOptions.swift) starts two seconds after launch, splits actions at `;` and separates each name from its argument at the first `:`. The first matching handler wins. Async work may finish later. Allow time for waits and reports before capture. Use `snapshot:1|<file.png>` to draw the window while the display sleeps.
- In the examples, replace `<…>` with a value, omit the brackets around optional arguments and use absolute paths for recordings and reports. File actions normally take paths relative to the active repository. Keep reports, screenshots and raw logs private.
- `-freshConversation YES` skips saved conversation state. It leaves file, Git, network and model actions available. A script can send prompts, approve requests or change files. Use the fixtures below to exercise those paths deliberately.
- `-repo demo` selects the Git target. Chat still starts in the workspace folder. To run a recorded turn inside the demo repository, keep `INITD_WS` pointing to the fixture’s parent workspace and pass `-workspaceRoot "$INITD_WS/demo"` as an extra app argument. This overrides the default folder supplied by `shot.sh`.

## Recorded conversations

To draw a transcript from a recording without launching a model turn, reuse the sample above.

```sh
stream="$PWD/scripts/fixtures/stream/tool-error.jsonl"
scripts/shot.sh "$sample/transcript" 6 -repo demo -freshConversation YES \
  -prFixture YES -claudeStatus missing -codexStatus missing \
  -open "tool:chat;transcript:$stream|Run the tests;expandsteps"
```

To exercise the Claude process pipes too, bind the selected provider to [fake-claude.sh](fake-claude.sh). Keep the provider selection, executable and status flags together. The fake can run shell steps from a recording, so use trusted [fixtures](fixtures/stream) in a disposable workspace.

```sh
scripts/shot.sh "$sample/turn" 8 -repo demo -workspaceRoot "$INITD_WS/demo" \
  -freshConversation YES -prFixture YES \
  -chatLead claude -claudeExecutable "$PWD/scripts/fake-claude.sh" \
  -claudeStatus ready -codexStatus missing -fakeStream "$stream" \
  -fakeLog "$sample/input.log" -open "tool:chat;send:Run the tests"
```

- `-chatLead claude` or `-chatLead codex` selects the preferred provider. In Debug, `-claudeExecutable <path>` and `-codexExecutable <path>` override CLI discovery. `-claudeStatus` and `-codexStatus` accept `missing` or `signedOut`. [Ready status](../Sources/Claude/ProviderAccounts.swift) requires an executable whose name starts with `fake-`.
- `-fakeLog <file>` records arguments and input. `-traceFile <file>` captures raw Claude traffic in both directions. `-claudeArguments "<flags>"` adds space-separated arguments to Claude sessions.
- **Real usage** is possible with `-initialPrompt "<text>"`, `send:<text>`, `steer`, `reviewsend`, questions attached to a new session and actions that ask a model for help. Use `-model haiku -ownPermissionPrompts YES` for an explicitly requested real Claude test. For display checks, prefer `permission`, `steps`, `question`, `plan` or `reviewpreview`.
- For first launch, use `-noWorkspace YES`. `-ghStatus missing` or `-ghStatus signedOut` simulates the GitHub CLI state. `recheck` repeats the requirements check.

### Composer and transcript

- `compose:<text>` fills a draft. `slash:/co` shows the command list. `composer:model` and `composer:effort` open menus. `model:<id>`, `effort:high` and `planfirst` change choices. `usage:38,20,55` previews context, five-hour and seven-day percentages. `steer` takes the first queued message.
- `plusmenu` shows the + menu and `plusmenu:<file>` exports it. `pluscommands[:skills]`, `plusattach:<path>[,<path>]`, `pluspin:<path>`, `mention[:<text>]`, `attach:src/cart.ts:12-14` and `pins` exercise the composer’s context controls. See [local slash handling](../Sources/Core/SlashCommands.swift) before using `send:` with a command.
- `transcript:<fixture.jsonl>|<prompt>` and `longtranscript:<fixture.jsonl>|<turns>` replay text. Try `expandsteps[:<n>]`, `scrolltop`, `scrollto:0.5`, `fulltranscript`, `measurescroll:<file>` or `measureopen:<file>`.
- `find:<text>` opens conversation search. Navigate with `findnext` and `findprevious`. The dispatcher reserves `findreport` for Find in Files. Use `selectacross:<from>|<to>` or `selectall` followed by `copyselection:<file>` to inspect copied text.

### Permissions and review

- `permission` accepts `risky`, `fetch`, `edit` or `long` after a colon. `auditdemo` creates sample decisions and `decisions` opens the log. `allowonce` and `answerask:yes|2` act on a pending request. Replace `yes` with `always` or `no` and `2` with a delay in seconds. `openask` reopens its details.
- `question` and `plan` preview a request. `answerquery:1,3,send[|<seconds>]` chooses answers. Other steps include `other=<text>`, `skip`, `approve`, `keep=<notes>` or `words=<message>`. `openquery` reopens the answered request.
- For a recorded turn that edits the workspace, keep `-workspaceRoot "$INITD_WS/demo"` in the fake CLI example. Replace the stream with `-fakeStream "$PWD/scripts/fixtures/stream/turn-review.jsonl"`, add `-reviewStoryFixture "$PWD/scripts/fixtures/review-story.json"` and change the actions to `-open "tool:chat;send:Fix the rounding;review:turn"`. Other scopes are `review:uncommitted` and `review:branch`. Use `reviewby:file`, `reviewby:purpose` and `reviewunfold:chapter-2` to inspect the grouping.
- `reviewcomment:src/cart.ts:2|Keep the old name` adds a comment. `reviewsend` sends the comments. `reverthunk:0` asks about the first review hunk and `reverthunk:0|yes` reverts it. `undomenu` reports availability. `undo` previews turn undo and `undo:yes` confirms.

## Sessions

- `newSession` and `emptystate` start a new conversation. `history` adds sample history and `reopen:2` reopens the second most recent earlier conversation. Chat handles `reopen` first, including the bare form.
- `sessions` creates sample tabs and an example in a second repository when available. `selecttab:<n>` and `closetab:<n>` use session numbers starting at 1. `earlier` opens the menu of open and put-aside sessions. Export with `earlier:<file>`, `tabreport:<file>[|<seconds>]`, `tabmenu:<n>|<file>` or `repomenu:<file>`.
- `sessionsheet` opens branch options when the session folder is itself a Git repository. The multi-repo fixture root starts a new chat instead. `splitoff` uses the current session as parent. `startsession:<branch>|<message>` uses the active repository. An empty branch keeps its working copy. A named branch creates a worktree under `.claude/worktrees/`. A non-empty message is sent. `readonly:<ref>[|<question>]` also sends the optional question.
- `tool:sessions` opens Agent Sessions. Try `sessionunfold:<n>`, `sessionclick:<n>`, `sessionfile:<n>|<k>`, `sessionsearch:<text>`, `sessiontree:<file>` and `sessiontip:<n>[|<file.png>]`. The file action opens the session’s diff.
- [Monitoring external sessions is inactive](../Sources/App/MainWindowController+SessionTree.swift). Saved transcript tabs remain readable. `-observedFixture "$PWD/scripts/fixtures/observed"` alone does not start polling. `observedclick:<n>` and `observedtip:<n>[|<file.png>]` require populated rows.
- `tabneeds:unread,working,-,permission,failed` sets states in tab order and skips `-`. `needs:permission,question@plc-line` sets states by repository. `plan` is also available. `next` jumps to a session needing attention. `needsreport:<file>` records the Dock badge, menu bar and navigation state.

## Tool windows

The editor stays in the centre. `tool:<name>` reveals one panel on a side. `toolkey:<digit>` invokes the corresponding menu shortcut. These are the [panel names](../Sources/Core/ToolWindowLayout.swift) and default keys.

| Edge | Names and shortcuts |
| --- | --- |
| Left | `files` ⌘1, `changes` ⌘0 (Commit), `branches` ⌘9, `pullRequests` ⌘7, `sessions` ⌘8, `findInFiles` ⇧⌘F |
| Right | `chat` ⌘3, `pins` ⌘2, `browser` ⌘5 |
| Bottom | `run` ⌘4, `problems` ⌘6, `usages`, `history` |

- `hidetool:left`, `hidetool:right` and `hidetool:bottom` hide panels. `toolsizes:240,0.32,200` sets left width, right share and bottom height for visible panels. `framereport:<file>` writes their frames. Use `-windowSize 1100x720` to isolate layout, run configurations and keyboard shortcuts from saved preferences.
- `-sidebar files`, `-appearance light`, `-statusBar NO`, `-showIgnoredFiles YES` and `-browserURL <url>` set the initial view. `settings` opens Settings. `settings:keymap` selects the shortcut pane.
- `searchfield`, `doubleshift` or `palette:<text>` opens the palette. Try `palette:#lineTotal`, `palettedown[:<n>]`, `paletteup[:<n>]`, `palettereturn` to activate a result or `paletteclose`. Use `-paletteAskPreview YES` with `paletteask` to fill the composer. Otherwise it sends the query.
- `keymapsearch:<text>`, `keymaprecord:<title>` and `keymappress:<title>|shift+cmd+f` exercise shortcuts. Use `keymapreplace`, `keymapcancel`, `keymapreset:<title>` or `keymapreset:all`. Export with `keymapreport:<file>` or `settingssnapshot:[<seconds>|]<file.png>`.

### Glim and controls

- `glim:quiet`, `glim:working`, `glim:needs`, `glim:ready` and `glim:failed` hold a state. `glim:off` follows conversations again. Use `-glimStill YES` to freeze motion, `-glimLog <file>` for timing and `glimreport:<file>` for the status and menu bars.
- `about` shows About. Draw individual sheets with `aboutsnap:<file.png>`, `glimsheet:<file.png>`, `glimactions:<file.png>`, `glimmenubar:<file.png>`, `iconsheet:<file.png>`, `tipsheet:<file.png>`, `popsheet:<file.png>` and `intentsheet:<file.png>`.
- `tiplive[:<file.png>]` shows the Git sync popover. `tipload:<file>` exports Git details. `tipwalk` with `-tipLog <file>` records hover timing. `intentpress:<intent>[|fail]` plays a control’s motion. `-intentSlow 40` slows it for capture.
- `press:<label>` invokes an accessible AppKit control in the window. `menubar:File` writes that menu’s contents into chat.

## Git

**Use the demo repository and its local remote.** Some of these actions execute Git immediately. A fake chat provider does not intercept Git commands.

- `commitmessage:<text>` fills the Commit form (`\n` inserts a newline). `committick:<path>` toggles a file and `commitnow` presses Commit. The separate `commit` action asks the agent to commit. `pushmenu` reports whether Push is enabled. `push` runs Git directly.
- `branches` opens the menu. `switch:<branch>` chooses a branch. `tool:branches` opens the panel. Use `branchfilter:<text>`, `branchnew[:<name>]`, `branchfetch`, `branchworking` to simulate a busy repo, `branchwait:<seconds>` and `branchreport:<file>`.
- `branchaction:<branch>|<action>` accepts `select`, `checkout`, `new=<name>`, `branch=<name>`, `commits`, `compare`, `rename=<name>`, `delete`, `delete=go`, `delete=force`, `push` or `update`. `branchsession:<branch>|<title>` requires `-freshConversation YES` and creates a real worktree with a sample session, without a model turn.
- `branchaction:origin/fix/cart-rounding|commitfile=1:src/cart.ts` compares a commit’s file with its parent. `commit=<hash or n>` expands its files. `branchaction:main|comparefile=README.md` compares a file with the current branch. In an open diff use `diffnext[:<n>]`, `diffprev`, `diffunfold` and `diffunfold:off`.

### Pull requests

- `-prFixture YES` uses the fixture lists, details and recorded draft. It blocks publication. Other preview states are `loading`, `empty`, `signedOut`, `missing` and `error`. File diffs may fetch Git data and `prcheckout` can switch branches.
- `prs` or `tool:pullRequests` opens the list. `prfilter:<name>` selects `open`, `merged` or `closed`, or toggles `mine` or `review`. Use `prsearch:<text>` and `pr:demo#12` to open a request in the editor.
- `prfile:<path, name or number>` opens a diff. `prconversation` shows the discussion and `prreview:<text>` fills the review box. `prcreate` opens the form. `prdraft` can call Claude unless the fixture is selected.

## Files and editing

### Files tree and editor tabs

- `expand:<folder>` opens parents. `collapseall` closes the tree. `reveal:<path>` or `select:<path>` selects a row. Try `treefocus`, `treekey:down`, `treetype:<text>`, `hover:<path>`, `guides[:off]`, `sticky:<folder>[|<rows>]` and `quicklook:<path>`.
- `treemenu:<path>` records the row menu in chat. Adding `|<item title>` invokes it. `treedrag:<path>` and `treetimes` report drag contents and tree timings.
- `file:<path>` and `preview:<path>` open a file. Try `tabs:<path>,<path>` for kept tabs, `diff:<path>`, `line:<path>:<n>` or `anchor:<path>#<heading>`. Use `markdown:source`, `markdown:preview`, `link:<href>` and `wrap:on` or `wrap:off` for display and links.
- `back`, `forward`, `nexttab`, `keep`, `closetab` and `closeall` act on editor tabs. `movetab:left`, `movetab:right`, `movetab:<from>,<to>` and `tabdrag:<tab>,<gap>` change or preview placement. `readermenus` reports enabled actions. `readeronly` toggles chat and `conversation` reveals it. `claudechanged:<path>` simulates a file notification and `statusdemo` fills sample status fields.
- `split:<path>` splits right. `movetabgroup:right` or `movetabgroup:left` moves a tab. `focusgroup:left` or `focusgroup:right` changes focus. `closegroup` closes a group. `groupreport:<file>[|<seconds>]` shows both groups and their shared buffers.

### Editing steps

- Steps wait for an editable file. Use `caret:<line>[:<column>]`, `type:<text>` (`\n` Return, `\t` Tab, `\b` backtab), `editpaste:<text>`, `editundo`, `editredo`, `save`, `editclose`, `quit` and `wait:<seconds>`. `diskchange:<path>` rewrites the file externally. `editfind` and `editreplace` open the find bar. `editpress:<label>` presses a control in sequence.
- `addcaret:3:4` toggles a caret. `column:2:1-5:6` and `selecttext:2:1-5:6` select a rectangle or range. `edit:<command>` accepts `comment`, `duplicate`, `deleteline`, `moveup`, `movedown`, `nextoccurrence`, `alloccurrences`, `caretabove`, `caretbelow`, `esc` and text commands such as `deleteBackward`.
- `menukey:opt+shift+up[|composer]` checks shortcut routing. `editormenu:<line>:<col>|<file>` exports the context menu. `editreport:<file>`, `codereport:<file>`, `typebench:<file>` and `codebench:<file>` report buffer state, carets or timings.

### Inline edits and changes

- `-inlineEditFixture "$PWD/scripts/fixtures/inline-edit.json"` provides a recorded answer for `src/api.ts:7-11`. `-inlineEditFixtureDelay <seconds>` holds it. `inlineedit:<file>:<from>-<to>[|<instruction>]` opens ⌘I. Supplying an instruction sends it. Continue with `inlinesend:<text>`, `inlineretry`, `inlineaccept`, `inlinereject` and `inlinereport:<file>[|<seconds>]`.
- `hunkpeek:<n>`, `hunkrevert:<n>` and `hunknext` work on file changes. `hunkreview:uncommitted` or `hunkreview:branch` opens review directly. `reviewaccept:<n>` and `reviewrevert:<n>` act on its hunks.

### Search, blame and history

- `findinfiles:<text>`, `findoptions:case,word,regex` and `findmask:<globs>` search in sequence. `findselect:<n>` moves down by that many results. Use `findopen`, `findwait:<seconds>` and `findreport:<file>`. `replaceinfiles:<text>|<replacement>` previews replacements. `findreplace:ask` asks first. `findreplace:all` or `findreplace:file=<path>` writes changes. `findundo` undoes the replacement.
- `blame` and `blame:off` toggle annotations. Try `blametip:<line>[|<file.png>]`, `blameclick:<line>` and `blamereport:<file>`.
- `filehistory:<path>` loads Git history. `historyclick:<n>` shows a change. `historycompare:<n>` compares with the previously selected revision. `historycurrent:<n>` compares with the current file. `historyreport:<file>[|<seconds>]` exports the view.
- Local history is keyed by repository folder. `localsave:<path>|<text>` and `localedit:<who>|<path>|<text>[|<minutes ago>]` write versions. Use `claude=<title>`, `outside`, `replace=<detail>` or `revert=<detail>` for the source and `\n` for line breaks.
- `localhistory:<path>` includes local versions. `recentchanges` opens Recent Changes. `localpick:<n>` selects a version. `localrevert:<n>[|before]` writes a version back. Use `localwait:<seconds>` and `localreport:<file>[|<seconds>]` to inspect it.

### Runs and problems

- `params:<path>` shows a script’s arguments. `run:<path> <arguments>` runs it. `runwidget` runs the selected configuration or open file. `runstop:<label>` stops a particular run and `runstop` stops all. `runsmenu` shows the scripts menu in chat and `runmenu:<file>` exports the toolbar menu.
- `run:scripts/check.sh` runs the fixture’s deliberately failing check. Follow a link with `runlink:<n>[|<seconds>]` or export the output and links with `runreport:<file>[|<seconds>]`.
- `problems[:<repo>]` opens repo checks, for example `problems:plc-line`. `healthfix:<id>` prepares a draft. `hide:<id>` and `unhide` change which checks are visible. `-plcSafetyFolders Safety` selects a protected folder.
- `problemnext[:<n>]` and `problemprev` navigate file diagnostics. `problemtip:<line>[|<file.png>]` shows a gutter popover. `problemsreport:<file>[|<seconds>]` lists run results and marks in the active file.

## Navigation

- `gotodef:<path>:<line>:<col>` invokes ⌘B. To show a choice, add a second declaration of `lineTotal` to the demo and use `gotodef:src/components/Cart.tsx:4:52`. `hoverlink:<line>:<col>` shows the link underline.
- `usages[:<word>]`, `usagenext[:<n>]`, `usageprev`, `usagesreport:<file>` and `showusages` exercise the results panel and popup. `symbols:<text>`, `recent`, `recentlocations` and `recentchanged` open the corresponding lists.
- `navopen:<path>:<line>`, `navtype:<text>` and `navwait:<seconds>` run in order with navigation. Use `quicktype:<text>`, `quickdown[:<n>]`, `quickreturn` and `quickclose`. Capture with `quicklist:<file>`, `quicksnap:<file.png>` or `navsnap:<file.png>`.
- `navreport:<file>` records index size, source and timings. `indexbench:<folder>|<file>` measures indexing, save and load. `-symbolIndexCold YES` skips loading the saved index while still allowing a new one to be saved.

### Folding

- Lines start at 1. Use `fold:<line>`, `unfold:<line>`, `foldall`, `unfoldall` and `foldlevel:<n>`. `foldcommand:<action>` routes `fold`, `unfold`, `foldall`, `unfoldall` or `level=<n>` through the menu at the caret. Try `foldhover[:off]`, `foldclick:<line>` and `foldplaceholder:<line>`.
- `foldreport:<file>[|<seconds>]` records regions, folds, menu state and layout. Its `kept:` line reports how many folds were restored. To check persistence, fold a file and then use `foldclose;foldopen:<path>` or relaunch on the same workspace and inspect the report. Change the file between launches to test matching by text.
- `foldopen:<path>` and `foldclose` wait for preceding editing steps. `file:<path>` opens immediately. `foldbench:<file>` times folding. With the fixture’s `huge.ts` open, `foldall;typebench:<file>` measures typing with regions folded. With `wrap:on`, `⟦…⟧→` marks a placeholder that extends beyond the wrap edge.

## Merge and rename

- Use `INITD_FIXTURE=merge` on the **first** launch with a new `INITD_WS`. `mergestart:fix/cart-tax` runs a real merge in `demo`. `mergeconflicts` shows the conflicts. `resolve:src/cart.ts` opens the three columns. Hide both side panels with `hidetool:left;hidetool:right` for a wider editor.
- `mergeaccept:1|left` resolves the first conflict with yours. Substitute `right` or `both` for the other choices. Use `mergeapplyall`, `mergenext` or `mergescroll:result|200` (also `yours` or `theirs`). For `mergeclaude`, use `-mergeClaudeFixture "$PWD/scripts/fixtures/merge-resolve.json"` and optionally `-mergeClaudeFixtureDelay <seconds>`. `mergeacceptclaude` takes the suggestions.
- `mergedone` applies remaining changes and marks the file resolved. `mergedone:leave` leaves pending changes out. Marking resolved writes and stages the file. `mergereport:<file>[|<seconds>]` exports the state.
- `rename:<path>:<line>:<col>[|<new name>]` invokes ⇧F6 and submits an optional name. `rename:src/api.ts:9:9|orders` is local. For the recorded check of `rename:src/cart.ts:1:17|lineSubtotal` use `-renameFixture "$PWD/scripts/fixtures/rename-judge.json"` and optionally `-renameFixtureDelay <seconds>`.
- Use `renametype:<text>`, `renamesubmit`, `renameescape`, `renametoggle:<n>`, `renamefile:<n>`, `renameopen:<n>`, `renamestop` and `renameask`. A scope check can call Claude without a fixture. `renameapply` writes the edits. `renameundo` and `renamecancel` undo or cancel.
- Size the preview with `tool:usages;toolsizes:220,0.36,380`. Use `renamewait:<seconds>`, `renamereport:<file>`, `renameprompt:<file>`, `renamesnap:<file.png>` and `renamefieldsnap:<file.png>` for timing, text and screenshots.
