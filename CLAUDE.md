# initd

macOS and Windows build the same Rust app in `src/`. Start with [README.md](README.md)
for setup, provider protocols and scope. Use `sh scripts/build.sh` for a debug build and
`sh scripts/build.sh test` for the regular tests. On macOS, `sh scripts/build.sh release`
packages `build/rust/initd Rust.app` and its ZIP. Only run `sh scripts/build.sh install`
when the user requests installation to `/Applications/initd Rust.app`.

Check the Rust code with `cargo fmt --check`, `cargo clippy --locked
--all-targets -- -D warnings` and `cargo test --locked`. The offscreen Rust previews are a test
target and never launch a window or contact a model. Keep the two providers equal, ordinary
prompts literal except for macros the user writes and enables, and isolated workflow edits in
temporary copies until explicit acceptance. The dark swatches and language tiles live
in `src/ui/theme.rs`, Flick in `assets/flick.png`, its pixel variants in `src/ui/art.rs` and the shared icons in
`assets/initd.iconset/`. Retain the black canvas, blue focus,
compact tool strips, centre editor and chat composer when adding controls. Compare previews
at small and large sizes using `sh scripts/check-rust.sh --previews`. See the [build guide](docs/manual/building.md) for
previews, Windows checks and optional provider probes.

## Rust source map

| Area | Start here |
| --- | --- |
| Sessions and prompts | [Profiles and queue batching](src/model.rs), [saved state and recovery](src/store.rs), [composer](src/ui/chat.rs) |
| Background agents | [Turn scheduling](src/engine.rs), [background jobs](src/engine/background.rs), [provider processes](src/provider/runtime.rs), [Agents panel](src/ui/agents.rs) |
| Provider events | [Claude task IDs](src/provider/claude/tasks.rs), [Codex agent turns](src/provider/codex/agents.rs), [Codex terminals](src/provider/codex/terminals.rs) |
| Local workflows | [Delegation](src/workflow.rs), [isolated copies and acceptance](src/workflow/copy.rs), [workflow panel](src/ui/workflows.rs) |
| Tests | [Fake CLI processes](scripts/fixtures/rust-providers.py), [engine tests](src/engine/tests.rs), [T3 recording replay](docs/provider-compatibility.md#replay-the-recordings) |

`sh scripts/check-rust.sh --providers` probes installed CLIs with isolated profiles and sends no prompts.
The [signed-in background agent tests](docs/manual/building.md#signed-in-background-agent-tests) use real accounts
and consume usage. Run them only when requested.
