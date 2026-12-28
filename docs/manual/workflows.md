[← Manual](README.md) · [initd](../../README.md)

# Group chat and learning

[Group chat](#group-chat) · [FreeHand](#freehand) · [Project rules and suggestions](#project-rules-and-suggestions)

## Group chat

Group chat replaces the Local workflow panel in the [development build](building.md#installers). Connect both accounts in **Settings → Providers**. Select **@Claude** or **@Codex** above the composer, or start a message with the name to address one provider directly. To invite both, mention the other provider inside your question. Check the names above the message before sending.

- With Claude selected, try “Assess this change, then let @Codex check your answer.”
- To reverse the roles, try “@Codex explain the bug and have @Claude verify your explanation.”
- For independent opinions, try “Propose a fix. @Codex suggest a separate approach.”

Names in quoted lines beginning with `>`, inline code and fenced code blocks stay literal. To invite the other provider, mention them in your own question outside the quote or code.

Both participants start in their own threads. They can work independently or use **chat_wait** to receive the other participant’s finished reply. Look for **Waiting for Claude** or **Waiting for Codex**. The queue advances after both finish. **Stop** in the composer stops both active participants. The app rejects circular waits and only your messages can invite another provider. Each participant uses its own account, model, permissions and project access. Both can see the same files, so avoid overlapping edits. Use regular chat for two participants. FreeHand runs separately.

**Preview prompt** shows the initial text prepared for each provider. Both receive your question. Only the first gets the attached files. Each provider keeps its own conversation and any enabled macro. Each mention includes up to four recent messages (6,600 bytes total) and up to three short excerpts of earlier user decisions or constraints, selected locally. When a thread resumes, initd uses its saved position to limit repeated context. A regular message without a mention stays with the selected provider.

In a mentioned turn, **chat_search** finds matching text and **chat_history** retrieves earlier messages in small pages. These tools read visible regular chat messages from this session since the last `/clear`. They exclude failed entries, FreeHand, raw tool logs, reasoning summaries and attachments. The preview shows the initial message. Later lookups and the other participant’s reply may add text. A participant can still see text quoted in a reply. Clearing a provider resets its own thread. The other provider may retain messages it has already received.

If a provider ran the other CLI, expand the exchange and choose **Ask Claude directly** or **Ask Codex directly**. This prepares a draft with the selected request and reply in place of recent messages. Review it before sending. Click the selected mention again to remove it. Each provider’s account usage and permissions apply.

## FreeHand

Click **FreeHand** in the model menu. The button reads **FreeHand on** when active. Hover over it for a brief explanation. The choice is saved on this computer for that provider and model across chats. **CLI default** has its own setting. New sends use the current setting. Running turns, queued prompts and saved schedules keep their original settings.

This is an adaptation of [Microsoft FreeHand](https://github.com/microsoft/FreeHand) for the installed CLIs. It replaces the usual base instructions with a short description of the workspace and available tools. Claude uses Bash. Codex keeps native tools with search, external integrations and several optional features disabled. Existing permission choices still apply. A shell can modify files within those permissions. Review the instructions in **Preview prompt** and use trusted projects.

Each provider has two conversations in a session. Switching FreeHand on starts or resumes its own conversation. Switching it off returns to the ordinary conversation. They share the project on disk. To carry a decision across, include it in your next prompt or use **Reply** to quote an earlier message. The context display, `/compact` and `/clear` follow the selected conversation. When available, FreeHand includes numeric context and prior-turn usage for that provider and mode as of draft time. Scheduled prompts omit that snapshot.

## Project rules and suggestions

Open **Settings → Learning**. Both switches start off. **Project rules** (SkillOpt in earlier versions) makes the rules you approved available. **Suggest rules** (earlier Sleep) requires it and lets you ask a model to propose changes from past chats, which uses tokens. The switches alone do not start an analysis. Your handwritten macros work independently.

Choose a folder and a specific model in chat, then return to **Settings → Learning**. **Rules** opens the current model’s review page. To request suggestions, turn on **Suggest rules** and follow these steps.

1. Select **Suggestions**. The selected model runs the analysis through its installed CLI. Choose Claude, Codex or both as the source. It starts with the same provider. Select at least four distinct completed turns. Choose **View** to inspect the full prompt and reply.
2. Check the destination and usage warning, confirm sharing and select **Suggest now**. Choosing the other provider or both can send Claude conversations to Codex or Codex conversations to Claude. The same transfer applies to idle runs. **Stop** cancels remaining work. Calls already made can still incur charges.
3. Open **Rules**, which now says **Changes to review**. Inspect the diff and **Evidence** before accepting or discarding each proposal. A learned rule belongs to this provider and model in this project. The shared skill has one approved copy for the whole project. **Review rollback** lets you step back through up to ten previous versions, including an empty starting version.
4. On **Macro**, enable the macro for this session and check **Include approved model rules and the shared project skill**, then **Save**. Do this for each model that should receive them. **Preview prompt** shows your text, model rules and shared skill before the request. They apply in ordinary and FreeHand chats. Commands skip them. Queued and scheduled prompts keep their original snapshot. Approving a change never turns a macro on.

**Check what applies.** Above the composer, hover over the macro summary to read the full text or click **Preview prompt**. Under **Applied**, select **Your macro**, **Learned rules** or **Shared skill** to inspect each included instruction. The complete prompt below shows the combined instructions followed by your draft. To check a previous turn, expand **Claude macro** or **Codex macro** beneath your sent message. This shows the instructions that went with that message even if you have since changed the rules. **Project rules** shows the current model rules and shared skill separately. Changes still awaiting review do not appear in the outgoing prompt.

**Scope and privacy.** A project means exactly the same working folders in the same order. initd offers up to 12 recent pairs across matching initd sessions, in the selected model’s ordinary or FreeHand mode. Each provider’s latest `/clear` in that chat and mode excludes earlier turns from future analysis. It leaves reviewed rules intact. initd skips failed, incomplete and oversized pairs (over 16 KiB per message). It uses message text only, excluding attachments, step details, injected macro prefixes and external CLI logs. It also supplies the approved target rules and shared skill. Message text may itself contain sensitive material. Redaction is best effort. Review it before sharing.

**When idle** is separate, recurring consent for the newest eligible turns, including future ones. One configuration is saved on this computer. While initd is open, it requires 30 minutes without activity in initd, no jobs or queue, new replies and at least 24 hours since the last run. A manual, cancelled or failed run also starts that cooldown. Turn it off from any chat with **Turn off** under **Settings → Learning** or in **Macro → Suggest rules**. No change is adopted automatically.

Turning off **Suggest rules** stops further analysis and clears idle consent. Turning off **Project rules** also turns off suggestions and excludes project rules from newly prepared prompts. Saved rules, macro text and existing queued or scheduled prompts are preserved. Turning **Project rules** on again restores the rules in previously opted-in sessions. Profiles saved before these switches were introduced require fresh consent for idle runs.

This adaptation of [Microsoft SkillOpt](https://github.com/microsoft/SkillOpt) and [SkillOpt-Sleep](https://github.com/microsoft/SkillOpt/blob/main/docs/sleep/README.md) runs in Rust. It asks for one recurring correction supported by multiple requests, compares text replies with and without the change on held-out turns, and asks the same model to score both orders. These scores are estimates. The [Sleep engine](../sleep-engine.md) makes at most five CLI calls per run. Provider usage and retention policies apply. Suggestions use separate temporary conversations and does not add these calls to the chat usage ledger.

Project rules, proposals, version history and idle preferences stay in initd’s local `sessions.json`. **Export SKILL.md…** saves the approved shared skill with front matter to a new file you choose, for example `initd-project/SKILL.md`. It never overwrites an existing file or installs a skill automatically. An exported copy is independent. Avoid loading it through the CLI as well as enabling the same macro.

---

[Manual](README.md) · [Privacy and recovery →](data.md)
