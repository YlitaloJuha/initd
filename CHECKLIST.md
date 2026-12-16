# initd · Implementation checklist

Updated 16 December 2026 against build `e2ecfb4`. Checked items are implemented in source. Open items describe remaining work or verification. The feature tree uses checkboxes for scope.

## Council · F8

- [x] **Claude answers → Ask Codex.** Edit the brief before sharing. Run the review in the background, allow Stop and keep the result tied to that answer. Tested with local CLI stand-ins.
- [ ] **Codex answers → Ask Claude.** Enable Codex as a chat lead first. Give Claude the same editable brief, background review, Stop control and unsent feedback draft.
- [ ] Verify both directions with signed-in CLIs. Confirm that agreement, concerns and insufficient context are distinct. A failed or cancelled review must never show a green light.

In either direction the user starts the review. The brief begins with the latest question, final answer and enabled folder rules. The reviewer gets only the material the user approves. Drafting feedback leaves the decision to send with the user.

## A · Folder sessions

- [x] A1 · Open ordinary files and folders without requiring Git or Claude.
- [x] A2 · Discover sibling and nested repositories and linked worktrees in one file tree.
- [x] A3 · Keep tabs, splits, unsaved edits and the folder conversation in place when the active repository changes.
- [x] A4 · Restore the selected folder, open files and tree state.
- [ ] A4 · Restore terminal working directories once interactive shells are available.
- [ ] A5 · Create, move, rename and trash files while tracking their open tabs.

## B · Editing and navigation

- [x] B1 · Put file tabs in the centre, the tree on the left and optional chat on the right.
- [ ] B2 · Expand the single recoverable untitled note to multiple scratch tabs. Add Save As for existing files and Finder drop.
- [ ] B3 · Check multi-caret commands and split editing across repositories. Both tools exist.
- [ ] B4 · Verify existing recovery, file history and save behaviour with two repositories and loose files.
- [ ] B5 · Scope search and replace to a subtree, one repository or the full folder.
- [ ] B6 · Combine quick open, symbols and usages across repositories. Show enough path to tell same-named files apart.

## C · Changes and Git

- [ ] C1 · Keep changed files visible under the tree, grouped by repository with status and line counts.
- [x] C2 · Inspect inline diffs and review or revert individual hunks.
- [ ] C3 · Make proposed, applied, saved and staged changes visually distinct.
- [ ] C4 · Review a turn across repositories while preserving pre-existing edits.
- [x] C5 · Target Git by the focused file’s owning repository. A loose file clears the Git target.
- [ ] C5 · Verify branch, commit and push controls keep each repository’s selections and message separate.
- [x] C6 · Retain the three-way merge editor with optional assistance.

## D · Terminal and Run

- [ ] D1 · Open a shell at a selected folder, a file’s parent or the session root.
- [ ] D2 · Embed an interactive terminal with a real pseudo-terminal. The lower panel currently shows Run output.
- [ ] D3 · Keep independent terminal tabs, splits and working directories.
- [x] D4 · Retain saved runs, output, rerun and Stop.
- [ ] D5 · Resolve error links using each run’s working directory after switching repositories.

## E · CLI setup and subscriptions

- [ ] E1 · Show independent installation and sign-in status for Claude Code and Codex. Council currently looks for a local Codex executable.
- [ ] E2 · Guide installation, sign-in and readiness checks for whichever CLI needs setup.
- [ ] E3 · Select either signed-in provider for chat and show its model, effort and account limits when available.
- [ ] E4 · Recover from an expired login without losing drafts or blocking the other provider.

## F · Chat, context and handoffs

- [x] F1 · Keep chat optional with folder conversations, pins, queued follow-ups, steering and Stop.
- [x] F2 · Keep ⌘L free of attachments. Freeze deliberately attached selections and offer a removable snapshot of both editor panes. Require explicit sharing for unsaved text via MCP.
- [ ] F2 · Link findings to file revisions and flag edits made after sharing.
- [ ] F3 · Add repository-aware diff and diagnostic tools and explicitly shared terminal excerpts.
- [ ] F4 · Extend Claude’s inline selection edits to the chosen provider, with preview and undo.
- [ ] F5 · Start and resume Codex-led conversations with their own history and the same folder rules.
- [ ] F5 · Switch the lead with an inspectable handoff while preserving each CLI’s resume state.
- [ ] F6 · Support explicit delegation in both directions with scoped files, linked findings and cancellation.
- [x] F7 · Save rules per folder. Apply them to each normal chat message, queued follow-up and steer. Offer pause and clear.

See [Council](#council--f8) for F8. Asking for an opinion leaves the original provider in charge.

## G · Native window and performance

- [x] G1 · Apply T3 Code’s black palette and preserve light appearance and readable saved transcripts.
- [ ] G2 · Audit native controls, keyboard shortcuts and accessibility across the updated layout.
- [ ] G3 · Check idle work, indexing and provider startup across large folder sessions.

## H · Existing extras

- [x] H2 · Retain the embedded browser.

Parked for now are H1 pull requests, H3 external session monitoring, H4 worktrees per conversation, H5 AI summaries, H6 AI-assisted rename and H7 decorative effects. Keep their source available.

## Verification · 15 December 2026

- [x] Built the Apple Silicon Debug app with Swift 5 language mode and the macOS 26.5 SDK. Verified its local signature.
- [x] Passed 295 test methods from 21 suites plus a workspace integration check using a local Swift assertion runner. This includes MCP request handling, folder rule persistence and queue capture, explicit attachments, brief scope and verdict parsing. Xcode, XcodeGen and XCTest were unavailable.
- [x] Passed 16 AppKit checks offscreen, including three tabs across two repos, an in-memory edit, a split, switching focus, a loose file, Chat visibility and a fresh reader restoring the tabs.
- [x] Passed 20 additional offscreen checks with local Claude and Codex stand-ins. Invoked the MCP handler directly to check opt-in sharing, the frozen excerpt and expiry. Verified that the first and queued requests each included the rule once, the third omitted it after clearing, and a review sent no follow-up.
- [x] Inspected the offscreen window with both repositories modified, with Chat visible and with a plain folder containing no Git repository.
- [ ] Run the standard Xcode test target and confirm a normal desktop launch. The sandbox blocked application registration. The offscreen harness deferred window creation, isolated app data and disabled menu bar notifications.
- [ ] Validate a live MCP connection. The sandbox blocked the local MCP listener. The direct handler checks passed.

To repeat the folder check, open a directory with `demo/src/user.ts`, `notes.md` and `services/accounts/src/user.ts`. Initialise separate repositories inside `demo` and `services/accounts`. Change both files and check both badges. Switch between the files, split the editor and open Chat. The branch follows focus, the note clears Git state, and the folder conversation and unsaved buffers stay in place.
