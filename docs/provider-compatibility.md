# CLI compatibility review

This review covers the [Rust desktop app](../README.md). The [signed-in checks on macOS](#signed-in-checks-on-macos) cover the 17 December background-agent fixes. See the [release checks](release.md#distribution-gates) for the remaining Windows and account checks.

Reviewed the Rust desktop adapters against [T3 Code at `8d0b009`](https://github.com/pingdotgg/t3code/tree/8d0b009648517e4d244ee12f50306b850d5ca613) on 16 December 2026. The review used T3’s source, regression tests and public recordings, the locally installed Codex app-server schema and the provider guides for [Codex](https://developers.openai.com/codex/app-server/) and [Claude](https://code.claude.com/docs/en/agent-sdk/user-input).

The most consequential problems involved associating a result or approval with the wrong turn. A queue can silently advance when an unrelated background reply arrives, or a stale approval can appear to authorise a different file. initd now checks the identities supplied by each protocol before releasing a turn or returning a decision.

## Chat details

- With multiple folders, initd sends an ordered list of folder names and repository guidance separately from the message. Claude receives it through `--append-system-prompt` or within the FreeHand system prompt. Codex receives it in the application context on each `turn/start`, including resumed conversations. This uses the experimental `additionalContext` field. Older CLIs may ignore or reject it. A single folder does not trigger this note.
- The list uses basenames and keeps the original numbering even when names repeat. Existing CLI directory arguments and sandbox settings still control access.

- Codex CLI 0.178.0 advertises `summary: "detailed"` in the installed `TurnStartParams` schema. initd requests it for ordinary chat when FreeHand is off. The [app-server stream](https://developers.openai.com/codex/app-server/) supplies `item/reasoning/summaryTextDelta` with an item ID and section index. The final `summary` array reconciles streamed sections. initd ignores `reasoning.content` and opts out of `item/reasoning/textDelta`.
- Claude Code supplies displayable [thinking summaries](https://platform.claude.com/docs/en/build-with-claude/thinking) through top-level `thinking_delta` events and completed `thinking` blocks when available. Model and client settings can omit these. Redacted blocks, signatures and child summaries stay out of chat. The app makes no additional request to generate a summary.
- The adapter keeps full textual tool results, including command output, returned patch text, MCP text and structured results. Binary payloads are excluded. The provider may limit what it sends. A late Codex terminal result attaches to its background report.
- Entries retain the existing step index. Results over 8 KiB are written to separate files in `history` before the log entry is committed. A missing file affects only its own disclosure. The retention preference controls new entries.

### Task lists

- Codex sends its whole plan with every `turn/plan/updated`, as `plan: [{step, status}]` with the status `pending`, `inProgress` or `completed`. T3’s `todo_list` recording confirms these fields and states, and `codex_recordings` replays it.
- Claude’s `TodoWrite` also writes the whole list, as `todos: [{content, status}]`. A recording confirms only the name of the tool. The fields come from T3’s code and tests.
- Claude’s `TaskCreate` (`subject`) and `TaskUpdate` (`taskId`, `status`, `subject`) change one entry. The number of a new one is in the text of the result, `Task #3 created successfully`, or in `tool_use_result.task.id`. No recording contains these tools. They too come from T3’s code and tests.
- A call changes the list once its result arrives without an error. Calls with a `parent_tool_use_id` and plans of Codex child threads are ignored. A `TaskUpdate` for a number this process never created belongs to an older list, so initd shows no list rather than a wrong count.

### Allow for this run

- [Claude](../src/provider/claude.rs) sends `permission_suggestions` with a `can_use_tool` request. initd offers the button when they include `addRules` updates that allow named tools. It shows every rule and returns only those updates in `updatedPermissions`, with the destination changed to `session` so the CLI writes nothing to its settings. Mode changes, added directories, other updates and unknown fields are left out. initd never makes up a rule. It honours `suppress_always_allow_rule` and `managed_rules_only`.
- [Codex](../src/provider/codex/requests.rs) receives `acceptForSession` for a plain command or for changes to listed files, which the line above the buttons names in full. `availableDecisions` must be absent or include it. The app-server schema describes the grant as the same approval cache entry for a command and the same files for a change. Command approvals in the T3 recordings do not offer it, so they show **Allow once** alone. Network access, terminal input, extra permissions, folder access and MCP confirmations have no such button.
- The grant lives in the CLI process and ends with it. A follow-up can [reuse that process](#background-work) only with the same provider settings, so a stricter permission mode starts a new one.

### Requests

- `can_use_tool` for `ExitPlanMode` carries the plan as Markdown in `input.plan`. T3’s code reads the same field. None of its recordings contains such a request. Without a readable plan the whole input is shown as JSON, like that of any other tool. For `Bash` and `PowerShell` initd shows `input.command` as text and every other field below it.
- A plan that the main conversation asks about becomes part of its reply. A subagent’s plan is shown only in the request.
- A declined Claude request returns `behavior: "deny"` with the `message` “Request declined”, followed by what you wrote in **Tell Claude what to change**. The decisions that Codex accepts for a request have no field for a text.

### Usage limits

- A turn names a limit only when the provider process running it reported that limit as used up, and only gives a time that is still ahead. If several are used up, the last one to reset counts. Otherwise the earlier general message stays. The time is rounded up to a full minute.
- Claude reports a `rate_limit_event` with `status`, `rateLimitType`, `resetsAt` in seconds and `overageStatus` or `isUsingOverage`. T3’s recordings confirm these fields for `allowed`. `rejected` comes from its code alone. A rejected window does not count while extra usage is allowed. The turn itself fails with `api_error_status` 429, or with `terminal_reason: "blocking_limit"`. T3’s `usage_limit` recording has a 429 without any reset time.
- Codex reports `account/rateLimits/updated` with `usedPercent`, `windowDurationMins` and `resetsAt` for a `primary` and a `secondary` window, which recordings confirm. At 100 percent a window is used up. Only the general `codex` limit counts. `usageLimitExceeded` in `codexErrorInfo` appears in the app-server schema and T3’s code, not in a recording.
- **Resume at** a reset time belongs to one pause of one queue and lasts until initd quits. It follows the system clock, so it also takes effect after the computer slept past the time. It sends only prompts that never started. See the [queue](../src/ui/chat/queue.rs) and the [timer](../src/ui/mod.rs).

### Lost conversations

- initd offers a new conversation only for the exact error about the conversation it tried to resume. For Claude this is `No conversation found with session ID`, in the `errors` of a `result` or on stderr. For Codex it is a `thread/resume` error with `no rollout found for thread id` or `session … is archived`. These texts come from T3’s code and tests. None of its recordings contains them. Every other error keeps the saved conversation, including `already has an active writer`.
- The draft uses the same excerpt as a [group chat mention](#group-chat). [Continuing](../src/model.rs) forgets one provider’s conversation in one mode and sends nothing.

### Compaction

- Codex reports an `item/completed` of type `contextCompaction`, and `thread/compacted` in older versions. Its generated schema marks the second as deprecated. T3’s recordings contain neither. Both complete the same line, so a version that sends both shows one. Codex gives no sizes.
- Claude reports `system/status` with `status: "compacting"`, then `compact_result`, and a `compact_boundary` with `pre_tokens` and `post_tokens` in `compact_metadata`. T3’s recordings `claude_compact_after_peer_turn` and `claude_compact_after_resume_wake` confirm these fields for a success. `compact_result: "failed"` with `compact_error` comes from T3’s code alone. The `result` of a failed `/compact` still says `success`, so initd fails the turn itself. A failed automatic compaction adds a line and the turn continues.
- **Compact first** assumes that Claude’s prompt cache lasts an hour. The CLI does not report when it expires.

### MCP servers and hooks

- Claude lists `mcp_servers` with a `name` and `status` in every `system/init`. T3’s recording `thread_fork_native_fork_local_rollback` confirms `connected` and `needs-auth`. `failed` comes from T3’s code. A server can still be `pending` at that point, and initd does not mention one that fails later.
- Codex sends `mcpServer/startupStatus/updated` with `name`, `status` and `error`. T3’s recordings confirm `starting`, `ready`, `failed` and `cancelled`. Older ones have no `threadId` or `failureReason`. The recorded failures leave `failureReason` empty. Its value `reauthenticationRequired` comes from the generated schema, and the advice to run `codex mcp login` in the error text from T3’s code. The event has no turn, so initd reads it before a turn starts and ignores other threads.
- A Codex `hook/completed` with `run.status: "stopped"` carries its reason in an entry of kind `stop`. This comes from the schema and T3’s tests. No recording contains a hook. A hook can also stop only the output of one tool, so initd waits and shows the reason if the turn ends before Codex starts another item.
- [Session info](../src/ui/info.rs) lists all of them per chat and provider, as last reported. Claude also names its `plugins` in `system/init`. That field comes from the SDK types and no recording confirms it. A plugin with a server appears once, under its server `plugin:name:server`. Codex names no plugins in a turn. Nothing is known before the first turn, after a restart or after a sign-in or sign-out, and a Claude server that was `pending` stays that way until the next turn. A Codex server that was `cancelled` has no known status.
- initd leaves out the servers it adds itself. It shows the cause of a failure without the transport details, and only if it contains nothing private.

### Browser questions

- initd asks about its browser tools itself, so the CLIs should not ask a second time. [Claude](../src/provider/claude.rs) gets the tools in `--allowedTools`, [Codex](../src/provider/codex.rs) gets `approval_mode: "approve"` for each. initd sets either only for a server that it added.
- With these settings neither CLI holds a call back, not even in Read only or a mode that denies prompts. The [rules in initd](../src/shared/access.rs) therefore decide every action.
- Your own deny and ask rules in Claude still win. A deny rule for `mcp__initd_browser` turns the tools off.
- `tabs`, `inspect` and `screenshot` are marked with `readOnlyHint`, because Claude's Plan mode asks about tools without it. For the other tools Claude can ask there in addition to initd.
- Codex waits 610 seconds for an answer, as with `chat_wait`. initd gives up after 600.

### FreeHand compatibility

- [Claude](../src/provider/claude.rs) uses `--system-prompt` and `--system-prompt-snapshot off` on new and resumed FreeHand turns. These turns use `--tools Bash` with strict MCP configuration. An unsupported CLI can reject these arguments.
- [Codex](../src/provider/codex.rs) sends `baseInstructions` on thread start and resume. It reads local configuration to disable configured MCP servers, disables web search and optional app, browser, image and multi-agent features, and keeps the selected sandbox and approval policy. Other native tools may remain available.
- [Prompt preview](../src/ui/prompt_preview.rs) uses the same per-provider message and FreeHand instruction builders as the adapters. Offline tests compare the rendered messages with the text echoed by both CLI fixtures. This checks what initd submits. Provider-added instructions, tool schemas and compaction remain under CLI control.

## Group chat

Run `INITD_LIVE_CHAT=group cargo test --locked --lib signed_in_group_chat -- --ignored` with both providers signed in on macOS. This uses both accounts. It checks Claude → Codex → Claude, including the saved transcript after reopening.

For a live coordination check, build the local MCP executable with `cargo build --locked`. Run `INITD_TEST_MCP_EXE="$PWD/target/debug/initd" INITD_LIVE_CHAT=coordination cargo test --locked --lib signed_in_coordination -- --ignored --nocapture` on macOS, adjusting the executable path for a custom target directory. This uses both accounts in a temporary project. The test checks retrieval from a 200-message backlog, actual peer answer delivery in each direction and a pair of independent tasks.

## What changed

| Case in T3 | Behaviour in initd |
| --- | --- |
| [Claude errors inside a success result](https://github.com/pingdotgg/t3code/blob/8d0b009648517e4d244ee12f50306b850d5ca613/apps/server/src/orchestration-v2/Adapters/ClaudeAdapter.test.ts#L5321-L5428) and [background work](https://github.com/pingdotgg/t3code/blob/8d0b009648517e4d244ee12f50306b850d5ca613/apps/server/src/orchestration-v2/Adapters/ClaudeAdapter.test.ts#L8058) | Check command lifecycle, originating prompt IDs, terminal reasons and API status. Ignore peer replies. Older CLIs may identify the sender only at the end, so provisional output can briefly appear. It is cleared on a foreign result. An exit without the requested result pauses the queue. |
| [Claude Auto fallback](https://github.com/pingdotgg/t3code/blob/8d0b009648517e4d244ee12f50306b850d5ca613/apps/server/src/orchestration-v2/Adapters/ClaudeAdapter.test.ts#L2305-L2331) and [subagent events](https://github.com/pingdotgg/t3code/blob/8d0b009648517e4d244ee12f50306b850d5ca613/apps/server/src/orchestration-v2/Adapters/ClaudeAdapter.test.ts#L9153) | Explain when Auto falls back to asking. Link a tool invocation to its task ID and ignore progress arriving after completion. Count file writes only on successful tool results. |
| [Codex start and Stop ordering](https://github.com/pingdotgg/t3code/blob/8d0b009648517e4d244ee12f50306b850d5ca613/apps/server/src/orchestration-v2/Adapters/CodexAdapter.test.ts#L1861-L1945) and [busy threads](https://github.com/pingdotgg/t3code/blob/8d0b009648517e4d244ee12f50306b850d5ca613/apps/server/src/orchestration-v2/Adapters/CodexAdapter.test.ts#L3297-L3357) | Wait briefly for a native start before interrupting. Retry a closing thread load once after the matching close event. Keep an existing writer in control. Individual stops use the CLI’s native IDs. [Process-group or Windows job cleanup](../src/process.rs) applies when the provider process shuts down. |
| [Codex retries](https://github.com/pingdotgg/t3code/blob/8d0b009648517e4d244ee12f50306b850d5ca613/apps/server/src/orchestration-v2/Adapters/CodexAdapter.test.ts#L3793) and [stale agent status](https://github.com/pingdotgg/t3code/blob/8d0b009648517e4d244ee12f50306b850d5ca613/apps/server/src/orchestration-v2/Adapters/CodexAdapter.test.ts#L6023-L6071) | Drop unfinished text on retry, retain completed commentary and reconcile the final message by item ID. A late agent list cannot reopen a finished child. A model change reported by Codex appears in the conversation and usage record. |
| [Questions](https://github.com/pingdotgg/t3code/blob/8d0b009648517e4d244ee12f50306b850d5ca613/apps/server/src/orchestration-v2/Adapters/CodexAdapter.test.ts#L2113-L2228) and [out-of-order approvals](https://github.com/pingdotgg/t3code/blob/8d0b009648517e4d244ee12f50306b850d5ca613/apps/server/src/orchestration-v2/Adapters/CodexAdapter.test.ts#L7045) | Keep original question IDs, including whitespace. Match callbacks to the parent or active descendant and file changes to the correct item. Remove withdrawn requests. Keep optional suggestions as editable drafts. |
| [Claude restored totals](https://github.com/pingdotgg/t3code/blob/8d0b009648517e4d244ee12f50306b850d5ca613/apps/server/src/orchestration-v2/Adapters/ClaudeAdapter.ts#L5495), [Claude history](https://github.com/pingdotgg/t3code/blob/8d0b009648517e4d244ee12f50306b850d5ca613/apps/server/src/provider/Drivers/claudeUsage.ts) and [Codex rollouts](https://github.com/pingdotgg/t3code/blob/8d0b009648517e4d244ee12f50306b850d5ca613/apps/server/src/provider/Drivers/codexUsage.ts) | Separate per-turn usage from restored session totals. Handle cache writes, advisor usage, forked history, stale snapshots and compaction markers. A user-approved Codex scan includes archived and compressed logs. |
| [CLI discovery](https://github.com/pingdotgg/t3code/blob/8d0b009648517e4d244ee12f50306b850d5ca613/apps/server/src/provider/Drivers/ClaudeExecutable.ts) and [text batching](https://github.com/pingdotgg/t3code/blob/8d0b009648517e4d244ee12f50306b850d5ca613/apps/server/src/orchestration-v2/Adapters/ProviderTextDeltaCoalescer.ts) | Look for native Windows executables in npm and WinGet layouts. Recheck the selected executable and package before launch. Show the first text immediately and batch small fragments for up to 25 ms or 8 KiB while streaming. Keep command output deltas and skip the redundant turn-wide diff. |

## Background work

The [provider runtime](../src/provider/runtime.rs) keeps a CLI connected while it reports live work. A foreground result advances the queue on success and pauses it on failure. Either way a running child can finish. Its files, errors and provider-initiated replies go to the original conversation. A notification never consumes a waiting prompt. initd sends no extra model request to collect a result. The CLI itself can start a notification turn, which can consume usage.

- [Claude tasks](../src/provider/claude/tasks.rs) use task IDs, run IDs and tool calls. The adapter tracks background agent launches, commands and monitors, reconciles complete task lists and skips ambient watchers. It accepts a final notification after a task disappears from the list. Stop uses the native task request after checking the current run. See the [Claude SDK](https://code.claude.com/docs/en/agent-sdk/typescript) and [T3’s task handling](https://github.com/pingdotgg/t3code/blob/8d0b009648517e4d244ee12f50306b850d5ca613/apps/server/src/orchestration-v2/Adapters/ClaudeAdapter.ts#L12281-L12304).
- [Codex agents](../src/provider/codex/agents.rs) follow child threads and nested turns, including older collaboration tool events. An interrupt targets a particular thread and turn. The parent’s activity item can announce completion before the child delivers its final snapshot. Unfinished commands are checked against the [local background terminal list](../src/provider/codex/terminals.rs), including pagination. Only matching items can be stopped. This experimental API can be missing on older versions. See [T3’s command reconciliation](https://github.com/pingdotgg/t3code/blob/8d0b009648517e4d244ee12f50306b850d5ca613/apps/server/src/orchestration-v2/Adapters/CodexAdapter.ts#L3606-L3651).
- [Session ownership](../src/engine/background.rs) is per provider. Reuse requires the same thread, CLI installation, folders and provider settings. A macro is part of the individual prompt. An unsent follow-up that fails validation stays in the paused queue. Another provider can run independently. Scheduled prompts skip busy sessions and CLI updates wait for that provider to be idle.
- **Lifetime** depends on the events the installed CLI reports. A quiet live task has no inactivity deadline. Once work settles, initd allows three seconds for a final provider follow-up to start. An active follow-up can continue beyond that window. The process closes when idle. Work that the CLI never reports or starts only after disconnection cannot deliver a later update. A crash or restart leaves an interruption notice and a paused queue. There is no service running after initd quits.

## Boundaries and next checks

- **Retries and routing.** initd tracks provider retries. It never repeats a failed turn, selects a substitute model, takes over a busy conversation or starts another provider by itself. After a failure the queue starts another paid turn only when the user resumes it, at once or at the time a [usage limit resets](#usage-limits). Check the conversation before retrying an interrupted operation. The CLI may already have applied work.
- **Interactive features.** Use the provider terminal for full-screen menus such as `/mcp`. [Plugins](manual/chat.md#plugins) have a page of their own. Secret questions, URL handoffs and MCP forms with fields are declined. Plain confirmations can be reviewed. Windows discovery skips shell wrappers without a recognised native executable.
- **Usage.** Counts are estimates when logs omit IDs or counters. A close burst of inherited events in a Codex fork is treated as copied history. Missing rate data can leave costs unpriced. Batching reduces local UI messages. The CLIs control internet requests.
- **Runtime validation.** The isolated probes check protocol support without submitting prompts. The [signed-in tests](manual/building.md#signed-in-background-agent-tests) require explicit opt-in and use real model turns. Real Codex permission requests, CLI upgrades and running the packaged GUI in a Windows ARM VM remain manual checks.

## Signed-in checks on macOS

On 17 December 2026 the [desktop queue tests](../src/ui/tests/background/live.rs) ran against Claude Code 2.1.332 and codex-cli 0.178.0-alpha.5. Both providers recalled a random code on the original thread while two agents were running and again after one was stopped. The tests switched sessions during each follow-up. Only the surviving agent wrote its completion file, and its result arrived in the original conversation before the CLI closed.

- Claude sent individual Bash requests for both agents. Progress descriptions can name the current tool, so initd keeps the original task name on the approval, agent row and final report. A stop notification that only repeats the name preserves the stop message.
- Codex confirmed `turn/interrupt` and reported the child turn as interrupted while its shell could still write files. initd now checks the terminal list for that thread, matches unfinished command items from the selected turn and calls `thread/backgroundTerminals/terminate` for each matching process. It waits for command completion or a fresh list confirming removal. A rejected stop leaves a confirmed survivor available to retry. An unavailable terminal list produces a failed report.

The [offline pipe tests](../src/engine/tests.rs) also cover multiple commands in one interrupted turn, a command exiting before the stop reply, a replacement turn, retrying a failed stop and older CLIs without terminal listing. The [offscreen UI test](../src/ui/tests/background.rs) selects an individual Stop button from another session using local stand-ins. It checks that the sibling completes and the result stays with its original session.

## Replay the recordings

Use a separate local [T3 checkout with the recorded fixtures](https://github.com/pingdotgg/t3code/tree/8d0b009648517e4d244ee12f50306b850d5ca613/apps/server/testkit/fixtures). To reproduce this review, use revision `8d0b009648517e4d244ee12f50306b850d5ca613`.

```sh
INITD_T3_SOURCE=/path/to/t3code sh scripts/check-rust.sh --t3
```

[The replay tests](../src/provider/recordings.rs) read 30 Claude and 21 Codex recordings as JSON on Unix. They check 81 terminal outcomes. Two recordings also leave a final prompt unresolved. The tests verify that a background result cannot finish those prompts. Six Claude recordings pass through a stand-in process with the original order of task events, replies and follow-ups. Five Codex recordings also run a second time with the parent completion moved earlier, including nested approvals. These variants are excluded from the count. The tests never execute T3 code or recorded commands.

[Local pipe tests](../src/engine/tests.rs) exercise both directions with [stand-in CLIs](../scripts/fixtures/rust-providers.py), including answers, declines, delayed acknowledgements, unexpected exits, image prompts and Stop. Use `--providers` for the installed handshake checks, `--windows` for the MSVC target and `--previews` for offscreen screenshots. Repeat the replay when updating a provider and add a local regression case for any changed behaviour.
