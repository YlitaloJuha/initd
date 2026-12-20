# initd · Implementation checklist

## Rust desktop · chat details · 18 December 2026

- [x] Replay Claude and Codex summary streams, final corrections and multi-part results. Check that private fields and child summaries stay out of chat. Check Codex retry and late terminal output.
- [x] Save and reopen a multi-page Unicode result with trailing whitespace. Use headless egui to expand the live and completed summaries, navigate to the last output page and copy the whole result.
- [x] Disable detail retention and check that the step index remains readable without creating an output file. Check legacy history and invalid file references.
- [ ] With explicit account authorization on Windows and macOS, check which models actually supply display summaries and compare a long command with what each local client sends.

## Rust desktop · local workflows · updated 20 December 2026

### Deterministic Windows ARM64 verification

- [x] Run `cargo test --locked workflow` with Python 3 and Git. The local fixture in `scripts/fixtures/workflow.py` simulates stream-JSON and app-server. No account prompts.
- [x] Test Claude → Codex and Codex → Claude. Hold the native writer after the first reply, leave a development server open, release the writer, inspect the last saved edit, return the zero-case finding, apply the lead fix and require a fresh agreement.
- [x] Simulate compaction on each provider turn and check that resume and fresh worker calls receive one harness. Keep compaction notices outside the verdict and lead reply.
- [x] Exercise authenticated capabilities and repeated delegate calls, stale attempts, unauthorized paths, sibling delivery and separate acknowledgement, timeouts, approval state, isolated copy conflicts and nested capacity.
- [x] Verify dirty and deleted Git files, multiple roots, ignored secrets, malformed and stale verdicts, both handoff directions after clear, interrupted dispatch, claimed delivery, a change before final publication and cancellation of a held writer.
- [x] Run headless egui with both Council directions, Collaborate and Swarm. Confirm one final chat entry and unchanged draft, queue and ordinary provider IDs.
- [x] Launch the built Windows executable with --initd-workflow-mcp, initialize stdio JSON-RPC, list all seven tools and round-trip an authenticated capabilities call with a local mock endpoint.
- [x] Check installed client metadata with `cargo test --locked --lib installed_workflow_protocols -- --ignored`.

### Live Windows verification · explicit account authorization required

- [x] Exercise Delegate, both Council directions, Review, Collaborate and Swarm through the live integration drivers on Windows 11 ARM64 (19 December). A claimed delivery stayed paused on reload. Separate approval cases passed. The following manual scenarios still need the packaged UI.
- [ ] Follow the [Delegate example](docs/manual/workflows.md#local-workflows) with Claude as lead and Codex as the managed worker. Verify the worker receives the selected evidence, the lead receives its report and the original draft stays intact.
- [ ] In a disposable project use the [two Council runs](docs/manual/workflows.md#local-workflows). Verify the native worker and approval owner, saved revision, reported checks and a single final answer. Inspect actual tool registration, read-only policy and context after compaction.
- [ ] Test Stop under load, hand off at a safe point, edit a reviewed file, then restart while a delivery is claimed. Verify no prompt runs before the user resolves uncertainty.

### macOS verification

- [x] Run the pinned Rust checks and offline fixtures on macOS with Git and Python 3.
- [x] Run both Council directions with real clients in the earlier authorized integration matrix. Test approvals and transfer separately.
- [ ] With explicit account authorization, exercise compaction, copy conflicts, Stop and recovery together in the packaged app.

## Rust desktop · 17 December 2026

The [Rust guide](README.md) explains how to build and use this target. See [Windows ARM64 and other manual checks](#windows-arm64-and-other-manual-checks) for outstanding verification. The [Swift editor](#swift-editor) has a separate checklist and test history.

- [x] Build an ARM64 Windows GUI executable and check the native MSVC target. Keep the Mac build separate from the installed editor.
- [x] Reuse the original dark palette, language tiles, app icon and Glim. Compare the same demo in the Swift and Rust layouts. Verify controls at 790 × 570 and larger desktop sizes.
- [x] Detect both CLIs, watch their local versions, refresh their model and effort catalogues, and surface provider-specific permissions and Fast options.
- [x] Compare the Rust adapters with [T3 Code’s provider cases](docs/provider-compatibility.md) and replay 51 public recordings offline. Cover interrupted turns, delayed starts, retries, reroutes, background replies and nested approvals.
- [x] Keep native background tasks and nested agents alive after a reply. Exercise same-process follow-ups, late files and approvals, single-agent and group cancellation, terminal discovery, separate usage, shutdown and recovery.
- [x] Answer and skip provider questions, withdraw resolved requests and preserve the next draft.
- [x] Preserve prompt text, resume independent threads, keep interactive commands local and send each queued follow-up in its own turn. Check Enter, Ctrl+Enter, Shift+Enter and old saved queues.
- [x] Render thumbnail and agent stacks in chat. Check finished provider activity, restored attachments, narrow layouts and a jump into earlier history while new files arrive.
- [x] Save appearance and per-provider defaults. Verify initd blue, light and dark modes, JetBrains Mono and explicit confirmation for unrestricted access.
- [x] Keep macros optional and specific to the provider and model. Preview the prefix, preserve queued settings, reset on model changes and skip commands.
- [x] Reuse folders in a fresh session. Show repository trees, changed files, active agents, recent subsessions and input/output files.
- [x] Show local Git line changes, upstream counts and generic file links. Test a failed save and a concurrent edit.
- [x] Request permission for a GitHub scan and page through results by recent commits or accessible repositories. Test the command flow with an offline stand-in.
- [x] Attach images, annotate a copy, undo strokes and apply or discard. Resolve generic file locations without compiler integrations.
- [x] Save local schedules, skip duplicates and busy sessions and expose context usage and compaction.
- [x] Read official release feeds and npm tags on demand, filter desktop mentions, pin and annotate ideas and flag new CLI capabilities. Check parsing against public samples.
- [x] Show usage across four time ranges with provider, speed and session filters, model breakdowns, cost estimates, editable prices, limits and optional local history scans.
- [x] Check resumed Claude costs and Codex counter resets, forked histories, repeated snapshots, compaction markers and compressed archives.
- [x] Reopen append-only histories and recover after an interrupted save. Measure local layout with 5,000 synthetic turns and a 1.8 MB document.
- [x] On macOS, run [signed-in tests](docs/manual/building.md#signed-in-background-agent-tests) with Claude and Codex. Start two agents, switch sessions, check follow-ups before and after stopping one agent, verify only the survivor writes its result and confirm the session closes. Answer Claude’s live shell requests.

The 17 December tests also covered the retired side-by-side comparison feature. They checked background work, rejected permissions, failures, discards, both choices of result and conflicts before applying changes.

### Rust 0.2.5 verification on 17 December 2026

On Windows ARM64, 118 library tests passed in both debug and release builds. Formatting and Clippy passed. An isolated run with simulated providers exercised 12 additional cases, including queued turns, errors and session switches. The offscreen chat checks covered both stacks at 790 × 570 and 4076 × 2400. They do not measure display refresh or input latency.

The ARM64 and x64 Windows installers passed isolated install, repair, upgrade, downgrade protection, locked-file and uninstall checks. Both macOS Universal executables passed architecture, resource and code-page hash checks on Windows. The ad hoc Mac build still needs native verification with Apple's tools and an install on macOS.

### Earlier Rust verification on 17 December 2026

The checks for `c84c364` covered 121 distinct tests across separate runs. The 109 standard tests passed in both debug and release builds. The 12 optional tests included four T3 replays, three isolated CLI checks, previews, public feed parsing, a local performance benchmark and [two signed-in checks](docs/provider-compatibility.md#signed-in-checks-on-macos). Only the last two sent model prompts.

The macOS and Windows ARM64 archives passed extraction and executable checks. The Windows executable was cross-built with LLVM-MinGW. The MSVC check ran Clippy.

### Windows ARM64 and other manual checks

- [x] Run the ARM64 and emulated x64 packages in Parallels. Check OpenGL and DirectX 12 rendering, open and cancel the folder chooser, and check US keyboard input.
- [x] Test Unicode text and bitmap clipboard reads in an isolated Windows station. Check keyboard focus, large fonts, simulated DPI changes and custom accent contrast in automated UI tests.
- [ ] Check paste in the interactive app, additional keyboard layouts, Windows contrast themes, monitor transitions and Stop during live provider work.
- [ ] Repeat the two-agent test in the Windows app with each native CLI. Switch sessions, answer a late approval and send a follow-up. Stop one agent, send another follow-up and verify only the survivor finishes. Check session closure.
- [x] Check real Codex permission requests on Windows, including concurrent child requests and replies in reverse order.
- [ ] Check CLI updates, other account-specific models and a private GitHub clone with user approval.
- [ ] Measure long-session performance and external network usage on the target VM. Local JSON sizes do not measure provider network traffic.

## Swift editor

This section tracks the [original macOS editor](docs/macos-editor.md) in `Sources/`. Checked items are implemented in that target. The dated verification records describe the environment during each Swift run. The signed-in Rust checks above do not verify Swift’s Council reviews.

### Council (F8)

- [x] **Claude answers → Ask Codex.** Edit the brief before sharing. Run the review in the background, allow Stop and keep the result tied to that answer. Tested with local CLI stand-ins.
- [x] **Codex answers → Ask Claude.** Review the editable brief in a separate Claude process with tools disabled. Support Stop, a verdict and a feedback draft addressed to Codex. Tested with local CLI stand-ins.
- [ ] Verify both directions with signed-in CLIs. Confirm that agreement, concerns and insufficient context are distinct. A failed or cancelled review must never show a green light.

In either direction the user starts the review. The brief begins with the latest question, final answer and enabled folder rules. The reviewer gets only the material the user approves. Drafting feedback leaves the decision to send with the user.

### A · Folder sessions

- [x] A1 · Open ordinary files and folders without Git or a provider CLI.
- [x] A2 · Discover sibling and nested repositories and linked worktrees in one file tree.
- [x] A3 · Keep tabs, splits, unsaved edits and the folder conversation in place when the active repository changes.
- [x] A4 · Restore the selected folder, open files and tree state.
- [ ] A4 · Restore terminal working directories once interactive shells are available.
- [ ] A5 · Create, move, rename and trash files while tracking their open tabs.

### B · Editing and navigation

- [x] B1 · Put file tabs in the centre, the tree on the left and optional chat on the right.
- [ ] B2 · Expand the single recoverable untitled note to multiple scratch tabs. Add Save As for existing files and Finder drop.
- [ ] B3 · Check multi-caret commands and split editing across repositories. Both tools exist.
- [ ] B4 · Verify existing recovery, file history and save behaviour with two repositories and loose files.
- [ ] B5 · Scope search and replace to a subtree, one repository or the full folder.
- [ ] B6 · Combine quick open, symbols and usages across repositories. Show enough path to tell same-named files apart.

### C · Changes and Git

- [ ] C1 · Keep changed files visible under the tree, grouped by repository with status and line counts.
- [x] C2 · Inspect inline diffs and review or revert individual hunks.
- [ ] C3 · Make proposed, applied, saved and staged changes visually distinct.
- [ ] C4 · Review a turn across repositories while preserving pre-existing edits.
- [x] C5 · Target Git by the focused file’s owning repository. A loose file clears the Git target.
- [ ] C5 · Verify branch, commit and push controls keep each repository’s selections and message separate.
- [x] C6 · Retain the three-way merge editor with optional assistance.

### D · Terminal and Run

- [ ] D1 · Open a shell at a selected folder, a file’s parent or the session root.
- [ ] D2 · Embed an interactive terminal with a real pseudo-terminal. The lower panel currently shows Run output.
- [ ] D3 · Keep independent terminal tabs, splits and working directories.
- [x] D4 · Retain saved runs, output, rerun and Stop.
- [ ] D5 · Resolve error links using each run’s working directory after switching repositories.

### E · CLI setup and subscriptions

- [x] E1 · Check Claude Code and Codex independently when Chat opens. Show which subscriptions are ready and offer a recheck.
- [x] E2 · Preview the official installer, require a click to run it and let the CLI handle browser sign-in. Recheck status after each step.
- [ ] E2 · Verify clean installation and real browser sign-in on a Mac with both accounts available.
- [x] E3 · Select either signed-in provider for chat and show its model, effort and account limits when available.
- [x] E4 · Reopen setup from Chat and Settings. Preserve unsent text and keep the other provider available.
- [ ] E4 · Exercise real subscription expiry and renewal during a running turn.

### F · Chat, context and handoffs

- [x] F1 · Keep chat optional with folder conversations, pins, queued follow-ups, steering and Stop.
- [x] F2 · Keep ⌘L free of attachments. Freeze deliberately attached selections and offer a removable snapshot of both editor panes. Require explicit sharing for unsaved text via MCP.
- [ ] F2 · Link findings to file revisions and flag edits made after sharing.
- [ ] F3 · Add repository-aware diff and diagnostic tools and explicitly shared terminal excerpts.
- [ ] F4 · Extend Claude’s inline selection edits to the chosen provider, with preview and undo.
- [x] F5 · Start and resume Codex-led conversations with their own thread IDs and the same folder rules. Stream replies, handle approvals, queue follow-ups and interrupt turns.
- [x] F5 · Choose a default provider, keep the draft in a blank chat and open a separate tab when choosing the other provider in an established chat.
- [ ] F5 · Switch the lead with an inspectable handoff while preserving each CLI’s resume state.
- [ ] F6 · Support explicit delegation in both directions with scoped files, linked findings and cancellation.
- [x] F7 · Save rules per folder. Apply them to each normal chat message, queued follow-up and steer. Offer pause and clear.

See [Council](#council-f8) for F8. The review leaves the original chat with its chosen provider.

### G · Native window and performance

- [x] G1 · Apply T3 Code’s black palette and preserve light appearance and readable saved transcripts.
- [ ] G2 · Audit native controls, keyboard shortcuts and accessibility across the updated layout.
- [ ] G3 · Check idle work, indexing and provider startup across large folder sessions.

### H · Existing extras

- [x] H2 · Retain the embedded browser.

Further development of H1 pull requests, H3 external session monitoring, H4 worktrees per conversation, H5 AI summaries, H6 AI-assisted rename and H7 decorative effects is parked. The Swift target still has pull request, branch-session and rename controls. External session monitoring is inactive. Existing transcript tabs remain readable.

### Swift source checks · 17 December 2026

The Swift compiler parsed the app and test sources. All 326 app sources passed type checking in Swift 5 mode with the macOS 26.5 SDK and a 14.4 deployment target, with 36 warnings. The local 27.3 Command Line Tools installation could not load `SwiftUIMacros.StateMacro`. The [fake CLI example](scripts/LAUNCH_OPTIONS.md#recorded-conversations) reproduced all 28 events in `tool-error.jsonl` through the process pipes. This check did not build the Xcode targets or launch the GUI.

### Swift provider parity verification · 16 December 2026

- [x] Built and locally signed the Apple Silicon Debug app. Verified the signature and executable again after extracting the ZIP.
- [x] Passed 41 offscreen checks with local CLI stand-ins, including a simulated login and recheck, draft preservation, independent thread IDs, resumption, stream assembly, approval denial, Stop, planning and reviews in both directions.
- [x] Connected the simulated Codex client to the app’s actual loopback MCP listener. Initialization and tool listing succeeded. The server declined a request for an editor snapshot that had not been shared.
- [x] Passed 317 checks in the local Swift runner. Coverage includes login methods, CLI argument mapping, Codex stream assembly, approval IDs, usage, repeated replies, interrupt handling and reviewer-specific verdicts.
- [x] Exercised the installed Codex app-server with an isolated home through initialization, account and model discovery and an ephemeral thread start. No user prompt was sent.
- [x] During this Swift check, Codex recognised ChatGPT sign-in and Claude Code reported signed out. This run used no subscription prompts.
- [ ] Confirm real Swift model turns, provider allowances, permission prompts and both Council review directions on signed-in CLIs.

### Swift editor and guidance verification · 15 December 2026

- [x] Built the Apple Silicon Debug app with Swift 5 language mode and the macOS 26.5 SDK. Verified its local signature.
- [x] Passed 295 test methods from 21 suites plus a workspace integration check using a local Swift assertion runner. This includes MCP request handling, folder rule persistence and queue capture, explicit attachments, brief scope and verdict parsing. Xcode, XcodeGen and XCTest were unavailable.
- [x] Passed 16 AppKit checks offscreen, including three tabs across two repos, an in-memory edit, a split, switching focus, a loose file, Chat visibility and a fresh reader restoring the tabs.
- [x] Passed 20 additional offscreen checks with local Claude and Codex stand-ins. Invoked the MCP handler directly to check opt-in sharing, the frozen excerpt and expiry. Verified that the first and queued requests each included the rule once, the third omitted it after clearing, and a review sent no follow-up.
- [x] Inspected the offscreen window with both repositories modified, with Chat visible and with a plain folder containing no Git repository.
- [ ] Run the standard Xcode test target and confirm a normal desktop launch. The sandbox blocked application registration. The offscreen harness deferred window creation, isolated app data and disabled menu bar notifications.
- [x] Tested MCP handlers directly. The loopback check passed in the provider parity run on 16 December.

To repeat the folder check, open a directory with `demo/src/user.ts`, `notes.md` and `services/accounts/src/user.ts`. Initialise separate repositories inside `demo` and `services/accounts`. Change both files and check both badges. Switch between the files, split the editor and open Chat. The branch follows focus, the note clears Git state, and the folder conversation and unsaved buffers stay in place.
