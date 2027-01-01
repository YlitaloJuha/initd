# Sleep engine

The engine behind **Suggest rules** in **Settings → Learning**. Sleep proposes one short addition to the selected model’s learned text or the
shared project skill. A person reviews the change before use. The engine never
edits a handwritten macro, changes model weights, enables a schedule or adopts
a proposal.

This is a native Rust adaptation of the
[SkillOpt-Sleep workflow](https://github.com/microsoft/SkillOpt/blob/main/docs/sleep/README.md)
and its [held-out validation gate](https://github.com/microsoft/SkillOpt/blob/main/skillopt_sleep/consolidate.py).
It uses initd’s installed provider CLIs. There is no Python package, plugin,
transcript importer, background service or separate model account to install.

## What goes to the provider

The Macro UI owns consent, project scope, source selection, completed turns,
review and storage. It passes pairs in chronological order. The selected
**target** provider and model perform every step, even when examples come
from both providers. This can send one provider’s chat text to the other.
Calls may incur charges. Keep sensitive chats out of the selection.

The engine only examines supplied pairs. It never searches for chat logs. It
considers the last 128 input pairs at most and keeps up to 12 usable pairs.
It checks each full field before shortening it. It skips empty, oversized
(over 64 KiB), suspicious or credential-like text, including common token
prefixes, key assignments, private keys, prompt overrides and invisible
control characters. It masks tokens resembling paths, URLs, email addresses
or IP addresses. It sends at most 1,200 characters per user message and 900
per historical reply. Source provider and model metadata stay out of prompts.

The exact current learned text and shared skill are included in mining and
replay. A sensitive or oversized current instruction stops the run before
transmission. Redaction is heuristic. It can miss secrets, identifiers and
instructions, particularly in unfamiliar formats or languages. It can also
discard useful examples. Review the selected chats and any proposed rule.

## How a rule qualifies

1. **Split before proposing.** Keep the newest copy of a repeated user
   message after ignoring case, punctuation and spacing. Require at least
   four usable pairs. Reserve the newest third, rounded down and bounded
   to two through four pairs. Stop if a training message contains a
   normalised held-out request. This catches literal overlap. Related tasks
   and paraphrases can still overlap.
2. **Propose one addition.** Only the earlier examples reach the proposer.
   Require quotes from at least two distinct training requests and verify
   them against the supplied excerpts. Reject unsupported, duplicate or
   suspicious rules. Append at most 220 plain-text characters, retaining
   existing approved text. Each resulting section is limited to 4,000
   characters. The two sections are never changed together.
3. **Replay twice.** In separate fresh processes, answer the same batch of
   held-out questions with current instructions and then with the proposed
   addition. Neither replay sees the historical replies. Identical replies
   end the comparison early.
4. **Compare in both orders.** Two further fresh calls see the questions,
   paired answers and historical replies as fallible context. Neither call
   receives the proposed rule or which answer used it. The second swaps
   answer order. Scores are 0 for failure, 1 for partial fulfilment and 2
   for fulfilment. Missing, invalid, unsafe or mismatched results stop the run.
5. **Decide locally.** Require both comparisons to favour the changed answer
   on at least one common case. A lower score on any case in either order
   rejects the whole edit. Only the validated section is returned in full.
   Empty output means leave that section unchanged.

Evidence uses ordinal case numbers after filtering, counts and score pairs.
For example, `#3 1/1 → 2/2` means both comparisons scored the original answer
1 and the proposed version 2. Saved evidence omits quotes and replay text.
The same model proposes, answers and judges. One batch per version gives
limited, noisy evidence. It does not verify code, tests, real project effects,
durable improvement or transfer to another model. The same examples can
reappear in later runs. There is no separate final test set.

## CLI boundary

Each call starts the supplied executable directly in a fresh temporary
directory, private to the owner on Unix. Examples travel through stdin in a
JSON data section under fixed instructions. The child receives a limited
environment including platform and provider sign-in settings. Sleep excludes
the same shell API keys as normal chat. CLI authentication, administrator
policies and managed hooks still apply.
The engine keeps no transcript database or prompt files. Temporary directories
are removed on normal return, error and cancellation. A crash can leave
temporary files. Provider retention and CLI diagnostics are outside initd’s
control.

- **Claude Code** uses [non-interactive print mode](https://code.claude.com/docs/en/cli-reference)
  with safe and restricted modes, an empty tool list, strict MCP configuration
  with no servers, disabled commands and session persistence off. It requests
  one turn, passes the chosen model, disables automatic access fallback and
  accepts only a successful final JSON result. Claude resolves aliases such
  as `sonnet`. Older versions missing these flags will fail.
- **Codex** uses the experimental [isolated dynamic tools protocol](https://github.com/openai/codex/blob/main/codex-rs/app-server/README.md#isolated-dynamic-tools-experimental)
  over app-server stdio. It requires a compatible 0.179+ build, the OpenAI
  provider and the exact requested model. It requests an ephemeral thread,
  empty environments and tools, no inherited MCP, no history and no approvals.
  The server must acknowledge isolation, model and sandbox settings before
  receiving examples. An older or incompatible CLI stops the run. There is
  no automatic executable switch or fallback to an ordinary coding session.

The UI and engine share a limit of **five CLI calls per run**. If the supplied
budget is below five, the engine starts no calls. This counts CLI invocations.
It cannot cap provider-internal retries, requests, tokens or charges. Each
call has a 90-second timeout. Cancellation or timeout drops the process
group or Windows Job Object. Sign-in, network and protocol failures produce
an error without raw provider output or a substitute proposal.

The caller runs `sleep::run` on a worker and supplies its cancellation flag.
`sleep::idle_due` requires at least 30 minutes idle and at least 24 hours
since the previous run. The UI checks consent, new work and job state.

## Offline verification

Run `cargo test --locked --offline --lib sleep::` with the project’s Rust
toolchain and cached dependencies. Synthetic fixtures cover split integrity,
both rule destinations, order effects, regressions, malformed replies, privacy
checks, limits, cancellation and timing. Unix tests also exercise both CLI
transports with local stand-ins. They require no account or live model.
