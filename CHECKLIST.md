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

The [Rust guide](README.md) explains how to build and use this target. See [Windows ARM64 and other manual checks](#windows-arm64-and-other-manual-checks) for outstanding verification.

- [x] Build an ARM64 Windows GUI executable and check the native MSVC target. Keep the Mac build separate from the installed editor.
- [x] Reuse the original dark palette, language tiles, app icon and Glim. Verify controls at 790 × 570 and larger desktop sizes.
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
