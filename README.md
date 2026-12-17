# initd

A Rust desktop workspace for Claude Code and Codex. Open a few folders, work with either provider, or compare their solutions in Duet. The interface uses egui and native windows. The original [Swift editor for macOS](docs/macos-editor.md) has its own build and data. Its Xcode, browser and IDE tools remain separate.

[Background agents](#background-agents) · [Duet](#duet) · [Build and verify](#build-and-verify) · [CLI compatibility](docs/provider-compatibility.md) · [Verification checklist](CHECKLIST.md)

## Start

1. Unzip the Windows ARM64 bundle and run `initd.exe` inside the VM, or unzip the Apple Silicon bundle and open `initd Rust.app`. These are local development builds. Windows is unsigned and the Mac bundle is ad hoc signed. Windows uses Direct3D 12. Install the CLI tools inside the same OS as initd.
2. Install [Claude Code](https://code.claude.com/docs/en/setup) or the [Codex CLI](https://developers.openai.com/codex/cli/). Use `claude auth login` or `codex login` in your terminal. Open **Providers → Check again** to refresh sign-in, versions and model options. Use both CLIs for Duet.
3. Choose one or more project folders without overlap. The first is the working directory. **New session** starts with no folders. Its dropdown offers **New session with same folders** to reuse the current list in a fresh conversation.
4. Choose Claude, Codex or Duet. Enter submits a prompt and Shift+Enter inserts a newline. Each provider has its own conversation in a session. With the composer empty, **Ask Claude** or **Ask Codex** copies a successful reply into an editable draft for the other provider. You decide what to send.

Both new-session options keep the destination, queue mode and each provider’s model and effort. They reset permissions to **Ask first**, turn off Fast and macros, and clear custom compaction limits.

initd adds no routing instructions or assigned roles. The only optional prefix is a model macro you write and enable yourself. Your CLI may load its own instructions, project settings and tools. Use trusted folders. A normal turn works directly on disk according to its selected permissions. Save any editor changes you want the provider to see first.

## The workspace

The black canvas, blue tab edge, slim tool strips and Glim status indicator follow the original initd editor. Files and Git open on the left. Selecting a file puts the editor in the centre and the conversation on the right. A finished Duet expands to use the whole workspace. Choose **Show workspace** to put it back beside the editor.

Use Ctrl on Windows or Command on macOS with the keys below.

| Key | Action |
| --- | --- |
| K | Search files, sessions and actions |
| L | Focus the prompt |
| O | Choose folders |
| 1 | Show Files |
| B | Toggle the sidebar |
| S | Save the current file |
| N | New session |
| U | Open Usage |

## Sending and reviewing

- **Sequential** sends one queued prompt per turn. **Queue all** combines adjacent compatible prompts on the next turn, separated by a blank line. A change of destination, selected provider settings or macro starts a new batch. Slash commands and compaction run separately. A batch can include up to eight images.
- **View queue** lets you inspect or remove waiting prompts. **Pause** leaves the running turn alone. The queue pauses if you stop a foreground turn or the turn fails. Waiting prompts also reopen paused after a restart. Review them before choosing **Resume queue**.
- **Context** shows usage and limits when the CLI reports them. Select one provider with an existing thread to use **Compact now** or `/compact`. **Auto-compact limit** accepts 100,000 to 10,000,000 tokens. The provider controls compaction and may impose its own limit.
- **Models** come from [Codex app-server](https://developers.openai.com/codex/app-server/) and [Claude Code](https://code.claude.com/docs/en/cli-reference) on this computer. Pick an explicit model to see the efforts it advertises, including Persistent where available. Fast only appears on a supporting model. Subscription limits and charges still apply.
- **Macro** is optional for each provider and model. Choose an explicit model, write your text, preview it and enable it for this session. A new session or a change of model starts with it off. A macro is added once per turn after batching. Commands skip it. The queue and schedules keep the version you chose at the time. In Duet the main request stays the same and each side sees only its own optional prefix.
- **Permissions** are per provider. Claude offers **Ask first**, **Plan**, **Accept edits**, **Deny prompts**, **Auto** where supported and **Bypass permissions**. Codex offers **Ask first** (untrusted command approvals), **Workspace** (on-request approvals), **Read only**, **Workspace · deny prompts** and **Full access**. Bypass and Full access require confirmation and reset to Ask first on restart, including in the queue. Duet uses fixed limits.
- **Questions and approvals** appear above the composer. Answer or skip a question without disturbing your next draft. Approvals show the requesting agent and the command, file paths or permission scope when available. A withdrawn request disappears. Some Codex replies offer follow-up choices. Choosing one prepares a draft for you to review and send.
- **Commands** include `/new`, `/same`, `/sessions` (`/resume`), `/settings` (`/config` or `/login`), `/help` (`/`) and the [usage commands](#usage). `/login` opens Providers. Sign in through the CLI. Interactive menus such as `/plugins`, `/model` and `/agents` stay local. initd keeps your draft and shows terminal instructions, including a copyable plugin listing command for `/plugins`. Unrecognised Claude commands may be skills and go through unchanged. Unknown Codex and Duet commands stay in the composer.
- **Files and media** groups session inputs and outputs. Attach a file reference with **+ → Insert file path** or paste an image, open its thumbnail, and edit with Marker, Highlight and Undo. Apply saves a new attachment. Discard preserves the previous one. Attachments are resized to at most 2,048 pixels on the longest side and limited to 5 MiB per PNG.
- **Automations** saves the current text prompt, destination and options for a local time, daily or on weekdays. initd must be open. It skips busy sessions and missed times. Unrestricted access is unavailable and scheduled Duets still need review.

## Background agents

Ask Claude or Codex to run a task in the background. When the CLI reports ongoing work, initd keeps that process open after the reply. Switch sessions or keep chatting. Late answers, file changes and permission requests stay with the original session. **Needs you** marks a request waiting for an answer.

Open **Agents** or click the **Background** indicator to see active work across sessions and recent subsessions for the current session.

| Control | What it stops |
| --- | --- |
| **Stop** beside an agent or terminal | That run only. Outside Duet, the button appears when the CLI supplies a usable ID. |
| **Stop Claude** or **Stop Codex** | That provider’s background work in the session shown above the button. |
| **Stop** during a foreground turn | The active provider and its agents in this session. In Duet, both providers stop and the copies are discarded. |
| **Stop background work** when closing | Background jobs across sessions. Affected queues with waiting prompts pause. |

Stopping an agent leaves changes it has already written on disk. In Duet those writes stay in the temporary copies.

Codex can leave commands running after an interrupt. The agent shows **stopping** while initd checks and closes its remaining terminals. If a command survives, use **Stop** on that terminal in **Agents**. If the CLI cannot verify the result, initd reports that in the conversation.

A follow-up can reuse a live provider while its agents work. Answer any pending request from that provider first. A change to model, effort, Fast, permissions or the automatic compaction threshold waits for the provider to finish. A macro can change between turns. Both providers can work in the same session at once and share its files, so take care with overlapping edits.

Keep initd open. After an unexpected exit, initd marks interrupted work and pauses the queue for review. It never silently restarts an agent. See [CLI lifetimes and event handling](docs/provider-compatibility.md#background-work) and the [signed-in test results](docs/provider-compatibility.md#signed-in-checks-on-macos).

## Duet

Duet waits for earlier background work in the session. Both providers get the same request at the same time, each in a fresh, independent copy made from one baseline. Neither sees the other’s answer. The comparison opens when both sides and their background work finish. **Keep Claude** or **Keep Codex** applies one change set to the originals. **Discard both** drops both copies. Failed results cannot be applied.

- The snapshot uses on-disk files, including uncommitted and untracked work. It honours ignore rules and skips Git metadata, CLI settings directories, `.env` files and common build caches. Links and Windows reparse points are refused. The limit is 60,000 files or 1 GiB across all roots. Allow space for three copies.
- Claude uses restricted file tools with no shell. Codex uses an ephemeral workspace sandbox with tool networking off and approvals denied. Duet relies on the CLI restrictions and independent directories. It does not create an OS virtual machine. Use compatible CLIs and projects you trust.
- initd checks the hashes of affected originals and the reviewed files before applying. An unsaved edit or pending save to an affected file in any open session blocks acceptance. Unrelated edits and the Git index stay untouched. File writes use temporary files with best-effort rollback across a set. Large and binary files have summary previews. A pending review lives for the current process.

## Files and repositories

Install Git for **Git** status. **Files** and **Git** have separate trees for repositories, including nested repositories. The status bar shows changes and upstream counts for the selected repository. Saved, modified text files show changes against HEAD beside the line numbers. The editor wraps narrow panes automatically until you choose **Wrap** yourself.

The editor handles UTF-8 files up to 2 MiB. It pages large documents, checks for external changes before saving and pauses waiting queues on a save conflict. Generic `file:line[:column]` and `file#L12` links open files inside the workspace. Quote paths containing spaces. There is no debugger.

**Clone from GitHub** uses the [GitHub CLI](https://cli.github.com/) after `gh auth login`. Nothing is listed until **Allow scan**. **Recent commits** is the default and uses [GitHub’s recent contribution history](https://docs.github.com/en/graphql/reference/users). **All accessible** includes personal, organisation and collaborator repositories. Results depend on the account’s access. Pages contain up to 50 names and visibility flags. Select a repository and parent folder to request a filtered clone into a new directory.

## Usage

Open the chart icon, `/usage` or `/stats` for a dashboard inspired by [T3 Code’s usage view](https://github.com/pingdotgg/t3code/blob/main/docs/user/usage.md). Press T, C or L for tokens, cost or limits. Ctrl or Command plus Shift and 1–4 select 24 hours, 7 days, 30 days or 90 days. Filter by provider, speed or current session. Expand the session breakdown to see where usage came from.

- **Tokens** shows input, output, cache reads and writes, cache hit rate and model breakdowns. Reasoning tokens count towards output. Each side of Duet counts even when both results are discarded. Metered background follow-ups appear in the turn totals with a separate background count. Time spent waiting for an agent is excluded from their mean response time.
- **Cost** estimates the API value in USD. Actual subscription charges can differ. The app prefers a CLI-reported amount when available. Choose a model to override prices locally. The built-in rates use standard short-context [Claude pricing](https://platform.claude.com/docs/en/about-claude/pricing) and [OpenAI pricing](https://developers.openai.com/api/docs/pricing/) checked on 16 December 2026. Missing rates or unknown Fast premiums can leave entries unpriced. Long contexts, regional pricing and tool fees can change the total.
- **Limits** or `/usage-limits` shows each CLI’s last reported account windows and reset times. Signed-in Codex can refresh on demand. Claude updates on rate limit events. [Claude Code’s terminal commands](https://code.claude.com/docs/en/commands) also include `/usage`. Snapshots can go stale after an account switch.
- **Local history** is optional. Grant a single scan per provider to include other CLI sessions on this computer. The scan reads Claude project logs or Codex sessions and archives, including compressed `.jsonl.zst` rollouts. These files can contain prompts and replies. The scan keeps usage metadata in memory, skips known initd threads and uploads nothing. The limits are 90 days, 20,000 files, 512 MiB of data including decompression and 250,000 records. Use **Forget imported counts** or quit to clear them.

## Keeping up with providers

**Providers** watches the installed executables for changes once a minute. **Update** asks before running the provider’s updater. Update bundled CLIs through their supplying app. A successful discovery refreshes the menus and records newly available models, efforts and modes.

If a CLI changes after inspection, initd pauses the affected queue. Use **Providers → Check again** and review the prompt before retrying. An open Codex conversation may need to be closed in the other client. initd never takes over another writer or automatically resends a failed prompt. The [CLI compatibility review](docs/provider-compatibility.md) covers retries, permissions, usage accounting and which background events are visible.

**Provider updates → Check now** reads [Claude releases](https://claude.com/changelog), [Codex releases](https://developers.openai.com/codex/changelog/) and public [npm release tags](https://docs.npmjs.com/cli/v11/commands/npm-dist-tag/) for the two CLIs. Filter **Desktop mentions**, pin ideas, add notes and copy your shortlist. You can opt into a daily check while open. Feed coverage depends on the publishers. Release notes never install code or turn on settings. A desktop announcement can appear before the local CLI supports it.

The UI communicates directly with CLI processes over standard input and output. It sends the current turn and resumes using the provider’s thread ID. Images use local paths for Codex and inline PNG data for Claude. Feed requests use curl with compression and conditional requests where available. The providers control network transport and billing. Local message sizes do not measure internet traffic.

## Local data

The Rust app allows one instance per data directory. Its default locations are `%LOCALAPPDATA%\initd\initd-rust\data` on Windows and `~/Library/Application Support/dev.initd.initd-rust` on macOS.

`sessions.json` stores drafts, folders, macros, queues, schedules, price overrides, release notes and the indexes for the session logs. Completed transcript entries and usage records go into separate JSONL files under `history`. Images are stored under `media`. Close initd before backing up the whole directory. These files are unencrypted. Login stays with the CLIs, which can retain their own history. There is no automatic migration from the Swift app.

## Build and verify

Use rustup with the pinned toolchain in `rust-toolchain.toml`. On a Windows ARM64 machine, install Visual Studio C++ Build Tools with the ARM64 toolset and Windows SDK.

```sh
rustup target add aarch64-pc-windows-msvc
cargo build --locked --release --target aarch64-pc-windows-msvc
```

On macOS, install the Xcode command line tools. To cross-build Windows ARM64, put the [LLVM-MinGW](https://github.com/mstorsjo/llvm-mingw/releases) `bin` directory on PATH. The packaging scripts write to `build/rust/` and leave installed copies alone.

```sh
cargo run --locked -- /path/to/project /path/to/another
sh scripts/package-rust.sh mac
rustup target add aarch64-pc-windows-gnullvm
sh scripts/package-rust.sh windows-arm64
```

The regular tests use local files and, on Unix, Python 3 stand-ins for the providers and GitHub. Run the manual workflow with any combination of the optional flags. Preview rendering writes PNGs to `build/` without opening a window. The benchmark measures CPU layout and tessellation, excluding the GPU and provider network. The optional provider probes use empty config folders and submit no model prompts. The feeds step downloads only public samples. See the [verification checklist](CHECKLIST.md) for what still needs the target VM or signed-in accounts.

```sh
rustup component add clippy rustfmt
sh scripts/check-rust.sh
rustup target add aarch64-pc-windows-msvc
sh scripts/check-rust.sh --windows --previews --benchmark --providers --feeds
```

`--windows` runs Clippy against the MSVC target. The separate `windows-arm64` packaging command cross-builds the GNU LLVM target. Neither command runs the app in the VM. The [Windows checklist](CHECKLIST.md#windows-arm64-and-other-manual-checks) covers the remaining runtime checks.

With a local T3 Code checkout, run `INITD_T3_SOURCE=/path/to/t3code sh scripts/check-rust.sh --t3` to replay the [selected public recordings](docs/provider-compatibility.md#replay-the-recordings). This test reads JSON and runs the Rust adapters offline.

### Signed-in background agent tests

These [optional Unix tests](src/ui/tests/background/live.rs) use your signed-in CLI and **consume real model usage**. Run each separately. Claude uses Haiku and Codex uses GPT-6 Luna at low effort. The regular checks and `--providers` skip both tests.

```sh
INITD_LIVE_AGENTS=claude cargo test --locked --lib signed_in_claude_agents -- --ignored --nocapture
INITD_LIVE_AGENTS=codex cargo test --locked --lib signed_in_codex_agents -- --ignored --nocapture
```

Each test starts two agents in a temporary project and asks the parent to recall a random code before and after stopping one agent. Both shell scripts wait on the same release file. Only the surviving agent should write its completion file and return a result. Tests may fail if the model ignores the launch instructions or a requested model is unavailable.

### Preview the editor

For a visual comparison with the Swift editor on macOS, supply a fresh workspace from the repository’s fixture script. This also verifies the real Git diff for `demo/src/cart.ts` and produces a double-resolution `build/demo.png`. Run this from the repository root.

```sh
mkdir -p build
fixture=$(mktemp -d "$PWD/build/sample-XXXXXX")
scripts/fixture.sh "$fixture/workspace"
INITD_PREVIEW_FIXTURE="$fixture/workspace" sh scripts/check-rust.sh --previews
```
