[← Manual](README.md) · [initd](../../README.md)

# Reviews and automation

[Local workflows](#local-workflows) · [FreeHand](#freehand) · [SkillOpt and Sleep](#skillopt-and-sleep)

## Local workflows

Use the installed Claude Code and Codex accounts on this computer. Both clients must be available under **Providers**. **Ask Claude** and **Ask Codex** prepare editable drafts. To delegate work between providers, start a local workflow.

1. Save your changes. In chat, type a request and leave it unsent. For example, “Ask Codex to check the zero case. Then fix the bounds check and run the project tests.”
2. Open **Paperclip → Local workflow → Delegate**. For this example, choose **Claude** as **Lead** and **Codex** as **Managed worker**. Check each provider's model, mode, effort and Fast setting. To change one, use the normal chat controls before authorizing. The lead gets its own fresh conversation, the current request and the selected macro once.
3. List the text files that workers may see, one relative path per line. With multiple folders use `1/src/lib.rs`, `2/tests/bounds.rs` and so on. For **Worker brief**, try “Trace the zero input and identify the first failing line.” Set constraints and acceptance criteria. The original workspace is available to the lead under its CLI permissions. File assignments guide the lead and do not confine its tools.
4. Set limits and select **Preview saved evidence**. Inspect the content for secrets, including deleted lines. Consent covers later saved revisions of these files. **Authorize and start** allows both providers to take additional turns within the grant. Starting a workflow leaves the original draft and queued prompts in place.
5. Select the workflow status above the composer or in **Agents** to inspect tasks, answer permissions, review isolated edits or stop work. The lead's final answer goes to the originating chat. An active workflow holds this chat's queue. Other chats remain usable.

| Policy | What happens |
| --- | --- |
| Delegate | A worker investigates a focused assignment. Enable isolated copies for an implementation assignment. The lead remains responsible. |
| Request review | A fresh reviewer assesses the saved revision after the lead's writers settle. The lead verifies the report. |
| Council | A fresh reviewer checks each revision. Concerns go back to the lead for verification and fixes. Insufficient evidence pauses the workflow. Agreement requires a current verdict and the lead's final verification. |
| Collaborate | The lead's provider designs a change and the other provider looks for test cases in parallel. The lead synthesizes their reports. |
| Swarm | Start with the two complementary assignments. The lead can add scoped tasks through the local tools, including same-provider workers. Depth above one allows narrower read-only subassignments. |

**Try the review in both directions.** Choose **Council**, **Claude** as lead and **Codex** as worker. Ask for the zero-case fix above, name the affected source and test files and set a brief such as “Check negative, zero and upper bounds. Cite the line and a reproducible case.” Allow five or more launches and two reviews for one fix-and-recheck round. Repeat in a separate test folder with **Codex** leading and **Claude** reviewing. The offline equivalent is `cargo test --locked adapter_round_trips_with_detached_writers_and_servers`. It uses local fixtures and never sends an account prompt.

**Hand off lead** holds new launches. Wait for in-flight work, copy decisions and approvals, inspect the preview and explicitly transfer to the other provider. Recent chat is optional and stops at the last clear. The destination starts a fresh workflow thread. Ordinary conversations stay separate.

**Limits and recovery.** Worker and turn limits count managed launches. The lead has its own slot. The dollar limit uses your per-turn reservation and available provider reports. It cannot cap actual charges, internal model calls or native agents. Stop revokes new launches. Saved changes remain. After interruption, examine the local journal details and files before choosing **Resume and authorize retries** or **Discard workflow**. A retry can repeat an accepted turn. A lost temporary copy cannot be recovered. The latest workflow per session is saved under `workflows/` in initd's local data folder, including briefs, selected history, reports and receipts. See [provider requirements and boundaries](../provider-compatibility.md#local-workflow-protocols).

## FreeHand

Click **FreeHand** in the model menu or use the switches for the current models under **Settings → Providers → FreeHand**. The button reads **FreeHand on** when active. Hover over it for a brief explanation. The choice is saved on this computer for that provider and model across chats. **CLI default** has its own setting. New sends use the current setting. Running turns, queued prompts and saved schedules keep their original settings. Managed local workflows use their own tools and instructions.

This is an adaptation of [Microsoft FreeHand](https://github.com/microsoft/FreeHand) for the installed CLIs. It replaces the usual base instructions with a short description of the workspace and available tools. Claude uses Bash. Codex keeps native tools with search, external integrations and several optional features disabled. Existing permission choices still apply. A shell can modify files within those permissions. Review the instructions in **Preview prompt** and use trusted projects.

Each provider has two conversations in a session. Switching FreeHand on starts or resumes its own conversation. Switching it off returns to the ordinary conversation. They share the project on disk. To carry a decision across, include it in your next prompt or use **Reply** to quote an earlier message. The context display, `/compact` and `/clear` follow the selected conversation. When available, FreeHand includes numeric context and prior-turn usage for that provider and mode as of draft time. Scheduled prompts omit that snapshot.

## SkillOpt and Sleep

Open **Settings → Learning**. Both switches start off. **SkillOpt** makes project rules available. **Sleep** requires SkillOpt and lets you ask a model to propose changes. Enabling the switches alone does not start an analysis. Your handwritten macros work independently.

Choose a folder and a specific model in chat, then return to **Settings → Learning**. **Project rules** opens the current model’s review panel. To request suggestions, enable Sleep and follow these steps.

1. Select **Configure Sleep**. The selected model runs the analysis through its installed CLI. Choose Claude, Codex or both as the source. It starts with the same provider. Select at least four distinct completed turns. Choose **View** to inspect the full prompt and reply.
2. Check the destination and usage warning, confirm sharing and select **Run Sleep now**. Choosing the other provider or both can send Claude conversations to Codex or Codex conversations to Claude. The same transfer applies to idle runs. **Stop Sleep** cancels remaining work. Calls already made can still incur charges.
3. Open **Review changes**. Inspect the diff and **Evidence** before accepting or discarding each proposal. A learned rule belongs to this provider and model in this project. The shared skill has one approved copy for the whole project. **Review rollback** lets you step back through up to ten previous versions, including an empty starting version.
4. On **Macro**, enable the macro for this session and check **Include approved model rules and the shared project skill**, then **Save**. Do this for each model that should receive them. **Preview prompt** shows your text, model rules and shared skill before the request. They apply in ordinary and FreeHand chats and once for a local workflow lead. Commands skip them. Queued and scheduled prompts keep their original snapshot. Approving a change never turns a macro on.

**Check what applies.** Above the composer, hover over the macro summary to read the full text or click **Preview prompt**. Under **Applied**, select **Your macro**, **Learned rules** or **Shared skill** to inspect each included instruction. The complete prompt below shows the combined instructions followed by your draft. To check a previous turn, expand **Claude macro** or **Codex macro** beneath your sent message. This shows the instructions that went with that message even if you have since changed the rules. **Project rules** shows the current model rules and shared skill separately. Changes still awaiting review do not appear in the outgoing prompt.

**Scope and privacy.** A project means exactly the same working folders in the same order. Sleep offers up to 12 recent pairs across matching initd sessions, in the selected model’s ordinary or FreeHand mode. Each provider’s latest `/clear` in that chat and mode excludes earlier turns from future analysis. It leaves reviewed rules intact. Sleep skips failed, incomplete and oversized pairs (over 16 KiB per message). It uses message text only, excluding attachments, step details, injected macro prefixes and external CLI logs. It also supplies the approved target rules and shared skill. Message text may itself contain sensitive material. Redaction is best effort. Review it before sharing.

**When idle** is separate, recurring consent for the newest eligible turns, including future ones. One configuration is saved on this computer. While initd is open, it requires 30 minutes without activity in initd, no jobs or queue, new replies and at least 24 hours since the last Sleep launch. A manual, cancelled or failed run also starts that cooldown. Disable it from any chat under **Settings → Learning → Disable idle Sleep** or in **Macro → Sleep**. No change is adopted automatically.

Turning off Sleep stops further analysis and clears idle consent. Turning off SkillOpt also turns off Sleep and excludes project rules from newly prepared prompts. Saved rules, macro text and existing queued or scheduled prompts are preserved. Re-enabling SkillOpt restores the rules in previously opted-in sessions. Profiles saved before these switches were introduced require fresh consent for idle runs.

This adaptation of [Microsoft SkillOpt](https://github.com/microsoft/SkillOpt) and [SkillOpt-Sleep](https://github.com/microsoft/SkillOpt/blob/main/docs/sleep/README.md) runs in Rust. It asks for one recurring correction supported by multiple requests, compares text replies with and without the change on held-out turns, and asks the same model to score both orders. These scores are estimates. The [Sleep engine](../sleep-engine.md) makes at most five CLI calls per run. Provider usage and retention policies apply. Sleep uses separate temporary conversations and does not add these calls to the chat usage ledger.

Project rules, proposals, version history and idle preferences stay in initd’s local `sessions.json`. **Export SKILL.md…** saves the approved shared skill with front matter to a new file you choose, for example `initd-project/SKILL.md`. It never overwrites an existing file or installs a skill automatically. An exported copy is independent. Avoid loading it through the CLI as well as enabling the same macro.

---

[Manual](README.md) · [Privacy and recovery →](data.md)
