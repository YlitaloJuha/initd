# initd · Editor and folder sessions

## Current pass

- [x] B1 · Keep the editor in the centre and move chat and its session tabs to the right. Keep the browser available.
- [x] G1 · Apply T3 Code’s black palette, remove the tinted frame and preserve the light appearance and readable saved transcripts.
- [x] A1 · Open ordinary files and folders without requiring Git or Claude.
- [x] A2 · Discover sibling and nested repositories and linked worktrees in one file tree.
- [x] A3 · Keep tabs, splits, unsaved edits and the folder conversation in place when the active repository changes.
- [x] A4 · Restore the selected folder, open files and tree state.
- [x] Verify Git target selection for both repositories and a loose file.
- [x] Build and test the app against a mixed folder.

## Chat and Council

- [x] F2 · Keep ⌘L free of attachments. Freeze deliberately attached selections and offer a removable snapshot of both editor panes. Require explicit sharing for unsaved text via MCP.
- [x] F7 · Save rules per folder. Apply them to each normal chat message, queued follow-up and steer. Offer pause and clear.
- [x] F8 · Review the latest Claude answer with Codex in the background. Preview the brief, stop the review and draft feedback without sending it. Keep an earlier verdict distinct from the latest answer.
- [ ] F2 · Link findings to file revisions and flag edits made after sharing.
- [ ] F5–F6 · Let Codex lead a conversation and request a review from Claude. Support explicit code handoffs in both directions.

## Verification · 15 December 2026

- [x] Built the Apple Silicon Debug app with Swift 5 language mode and the macOS 26.5 SDK. Verified its local signature.
- [x] Passed 295 test methods from 21 suites plus a workspace integration check using a local Swift assertion runner. This includes MCP request handling, folder rule persistence and queue capture, explicit attachments, brief scope and verdict parsing. Xcode, XcodeGen and XCTest were unavailable.
- [x] Passed 16 AppKit checks offscreen, including three tabs across two repos, an in-memory edit, a split, switching focus, a loose file, Chat visibility and a fresh reader restoring the tabs.
- [x] Passed 20 additional offscreen checks with local Claude and Codex stand-ins. Invoked the MCP handler directly to check opt-in sharing, the frozen excerpt and expiry. Verified that the first and queued requests each included the rule once, the third omitted it after clearing, and a review sent no follow-up.
- [x] Inspected the offscreen window with both repositories modified, with Chat visible and with a plain folder containing no Git repository.
- [ ] Run the standard Xcode test target and confirm a normal desktop launch. The sandbox blocked application registration. The offscreen harness deferred window creation, isolated app data and disabled menu bar notifications.
- [ ] Validate an authenticated review and a live MCP connection separately. The test run used local CLI stand-ins. The sandbox blocked the local MCP listener.

To repeat the folder check, open a directory with `demo/src/user.ts`, `notes.md` and `services/accounts/src/user.ts`. Initialise separate repositories inside `demo` and `services/accounts`. Change both files and check both badges. Switch between the files, split the editor and open Chat. The branch follows focus, the note clears Git state, and the folder conversation and unsaved buffers stay in place.

## Remaining scope

- [ ] A5 · Create, move, rename and trash files while tracking their open tabs.
- [ ] B2 · Multiple untitled tabs, Save As for existing files and Finder drop. A folder already has one recoverable untitled note.
- [ ] B3–B6 · Check the existing editing and recovery tools across roots. Complete folder-wide search, replace and symbol navigation.
- [ ] C · Persistent change list, per-repo review and Git operations.
- [ ] D · Interactive terminal and working-directory restore. The lower panel currently provides Run output.
- [ ] E and F · CLI setup, subscriptions, session handoff and repository-aware context tools.
- [ ] G2–G3 · Native controls, shortcuts and background work audit.
- [x] H2 · Retain the embedded browser.

H1 and H3–H7 are parked for now. Keep their source available while the main workflow changes.
