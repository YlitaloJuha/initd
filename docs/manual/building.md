[← Manual](README.md) · [initd](../../README.md)

# Building and testing

[Build and verify](#build-and-verify) · [Installers](#installers) · [Platform tools and portable builds](#platform-tools-and-portable-builds) · [Signed-in chat tests](#signed-in-chat-tests) · [Signed-in background agent tests](#signed-in-background-agent-tests) · [Preview the editor](#preview-the-editor)

## Build and verify

Windows and macOS build the same Rust and egui app from `src/`. The editor, chat, shortcuts, split panel, annotations and browser tools share one implementation. Small native adapters host the system browser and shell. The default build uses the artwork in `assets/`.

On Windows, initd uses OpenGL when the primary display adapter is Parallels so the VM can send drawing work to Metal. Other Windows systems use Direct3D 12. To override detection, set `INITD_RENDERER` to `dx12` or `glow` before launching initd. The app keeps both on purpose. Without OpenGL it would be about 0.2 MB smaller, and Parallels would draw on the processor. Without Direct3D it would be about 3.2 MB smaller, but could not start where the graphics driver has no OpenGL 2.

[Background agents](chat.md#background-agents) · [FreeHand](workflows.md#freehand) · [Project rules and suggestions](workflows.md#project-rules-and-suggestions) · [Group chat](workflows.md#group-chat) · [CLI compatibility](../provider-compatibility.md)

### Keys and passwords

Turn on the Git hooks once in each clone. They need Python 3.9 or later as `python3`.

```sh
git config core.hooksPath .githooks
```

A commit stops when a changed file has something that looks like a key or password. A push looks again at every new commit and its message, including what a later commit removed. The hooks show the kind of key, its place and its length, but none of its characters. Write a made-up key for a test in two parts, so that neither the hooks nor GitHub report it. `sh scripts/check-rust.sh` checks all tracked files and also runs in the desktop workflow, because `--no-verify` skips hooks.

### Installers

Use the pinned Rust toolchain and the platform build tools below. Both installers take their numeric `major.minor.patch` version from `Cargo.toml`. Bump it and refresh `Cargo.lock` before building an update. Keep the application IDs stable across releases.

Open **Settings → About** for the version, the GitHub repository and **Licenses** with all notices.

Both installers include the [MIT license](../../LICENSE), [third-party notices](../../licenses/THIRD-PARTY.txt) and the standard library copyright file from the active Rust toolchain. Find them in the Windows installation directory or under **Show Package Contents → Contents → Resources** in either macOS app. The Windows portable ZIP also includes all three files. See the [release and recovery guide](../release.md) for signing, notarization and rollback.

When changing the manifest, lockfile, toolchain or license inputs, run `python3 scripts/release-notices.py` from the repository root and review the [notice changes](../../THIRD_PARTY_NOTICES.md#maintaining-release-notices) before packaging. The checked-in notices let the MSVC packaging script run without Python.

On Windows, install Inno Setup 6.7 and put `ISCC.exe` on PATH or pass its path with `-Compiler`. The packaging script builds the MSVC target for the host by default. To target another CPU, install its Rust standard library and Visual C++ toolset and pass `-Architecture arm64` or `-Architecture x64`.

```powershell
.\scripts\package-windows.ps1
.\scripts\installer\test-windows.ps1
```

The installer is `build/rust/initd-<version>-windows-<arch>-setup.exe`. The test uses a temporary folder, a unique Start shortcut and a separate uninstall entry.

On macOS, `sh scripts/build.sh release` builds the portable app and `build/rust/initd-<version>-macos-<arch>-setup.zip`. Only `sh scripts/build.sh install` opens setup. For a single installer that runs natively on both Apple Silicon and Intel, use the universal build.

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
sh scripts/package-rust.sh mac-universal
```

To test the packaged app in a temporary directory, quit initd and run these commands from the repository root after building.

```sh
INITD_VERSION=$(plutil -extract CFBundleShortVersionString raw -o - "build/rust/initd Setup.app/Contents/Info.plist") \
  rustc --edition 2024 --test scripts/installer/macos.rs -o build/rust/test-setup
build/rust/test-setup
```

### Platform tools and portable builds

Use rustup with the pinned toolchain in `rust-toolchain.toml`. On a Windows ARM64 machine, install Visual Studio C++ Build Tools with the ARM64 toolset and Windows SDK.

```sh
rustup target add aarch64-pc-windows-msvc
cargo build --locked --release --target aarch64-pc-windows-msvc
```

The Windows MSVC build links the WebView2 loader into `initd.exe`. Install the current [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/) if missing. The native browser and terminal checks use a temporary profile, a loopback page and a local PowerShell child. They do not call a model.

```sh
cargo test --locked --release --target aarch64-pc-windows-msvc --lib -- --ignored native_webview_loopback native_html_preview_renders_css powershell_round_trip
```

On macOS, install the Xcode command line tools. To cross-build Windows ARM64, put the [LLVM-MinGW](https://github.com/mstorsjo/llvm-mingw/releases) `bin` directory and Python 3 on PATH. Keep the cross-built `WebView2Loader.dll` beside `initd.exe` after extraction. The packaging scripts write to `build/rust/` and leave installed copies alone.

```sh
cargo run --locked -- /path/to/project /path/to/another
sh scripts/build.sh release
rustup target add aarch64-pc-windows-gnullvm
sh scripts/package-rust.sh windows-arm64
```

The regular tests use local files and, on Unix, Python 3 stand-ins for the providers and GitHub. On macOS they also start a hidden web view with made-up pages to check that a password is noticed. No menu opens and the clipboard stays as it is. [This check](../../tests/webview.rs) is a program of its own, because WebKit needs the main thread. Run the manual workflow with any combination of the optional flags. Preview rendering writes PNGs to `build/` without opening a window. The benchmark measures CPU layout and tessellation, excluding the GPU and provider network. The optional provider probes use empty config folders and submit no model prompts. The feeds step downloads only public samples. See the [release checks](../release.md#distribution-gates) for what still needs the target VM or signed-in accounts.

```sh
rustup component add clippy rustfmt
sh scripts/check-rust.sh
sh scripts/check-rust.sh --windows --previews --benchmark --providers --feeds
```

The verification scripts select opt-in tests by their full names. If you move or rename one, update the matching call to `scripts/run-ignored.sh` too. A missing test fails the check even when the other tests pass.

The regular suite checks the contents of all 600 files in a temporary chat move. Both desktop jobs time the same move separately to avoid contention with other tests, and try up to three times in case the disk stalls. To repeat the timing on a quiet disk, run `cargo test --locked --lib many_small_files_move_quickly -- --ignored --nocapture`.

Run `cargo test --locked --lib -- skillopt sleep` for the offline consent, scope, prompt and engine fixtures. To render the Macro, review and suggestion panels at desktop and small-window sizes, use `INITD_SKILLOPT_PREVIEW=1 cargo test --locked --lib -- --ignored --exact ui::tests::previews`. `INITD_SHOTS=settings-learning,settings-about` renders only the pictures with these names. `INITD_SHOTS=page-opens` renders how a page in Settings opens, changes and closes, six moments in each picture.

To render a selection, run `INITD_SHOTS=code-stats,code-stats-small sh scripts/run-ignored.sh ui::tests::previews`. Choose names from one set of previews at a time. Every named image must be written by this run, even if a PNG with that name already exists in `build/`.

Run `cargo test --locked --lib -- onboarding provider::setup setup_does_not_wait` for the setup tests alone. They run the [welcome screen and settings](../../src/ui/tests/onboarding.rs) offscreen and compile a [local stand-in](../../scripts/fixtures/provider-setup.rs) into temporary storage. No provider download, browser session, user account or model usage is needed.

To check that a test covers a change, run it on the code from before the change as well.

```sh
sh scripts/prove-test.sh a_bare_at_sign
sh scripts/prove-test.sh a_bare_at_sign HEAD~1
```

The first argument selects tests by name. The second is the commit to compare with, or the last commit if you leave it out. The script runs the current tests on the current code and on the code of that commit. **Proved** means that the same set of tests passed now and all failed before. Check the failure reason it prints, because a test can also fail over something else. A filter that runs different tests in the two revisions, an interrupted run or a build failure gives no proof. The script works in a temporary copy and leaves your files and Git alone.

Keep regression tests under `tests/`, in `tests.rs`, in a top-level `#[cfg(test)]` module or in a top-level `#[test]` function. A separate module declared with `#[cfg(test)] mod test_support;` also brings its helpers into the comparison. The script stops when it finds a test it cannot separate from changed production code.

With a local T3 Code checkout, run `INITD_T3_SOURCE=/path/to/t3code sh scripts/check-rust.sh --t3` to replay the [selected public recordings](../provider-compatibility.md#replay-the-recordings). This test reads JSON and runs the Rust adapters offline.

### Signed-in chat tests

The [live chat tests](../../src/ui/tests/live_chat.rs) use temporary projects and **consume real model usage**. Each basic chat test sends a generated image, queues a question about the previous message, changes tabs and verifies the saved conversation.

Run one test at a time in PowerShell. Choose `claude` or `codex` for `$probe`. Normal test runs skip these checks.

```powershell
$probe = 'claude'
$env:INITD_LIVE_CHAT = $probe
try {
    cargo test --locked --lib "signed_in_${probe}_chat" -- --ignored --nocapture
} finally {
    Remove-Item Env:INITD_LIVE_CHAT
}
```

For a live steering check, use the same environment variable and replace the test filter with `signed_in_codex_steering` or `signed_in_claude_steering`. These tests check a correction, a queued follow-up, Stop, queue hold and resume in the same conversation. The `signed_in_reply_hint` filter checks that a real suggestion appears and Tab inserts it without sending. These tests use provider tokens and depend on model responses.

For a two-provider check, follow the [group chat test instructions](../provider-compatibility.md#group-chat). The opt-in tests use both accounts and check direct replies, history retrieval, waiting in both directions and independent tasks.

### Signed-in background agent tests

These [optional Unix tests](../../src/ui/tests/background/live.rs) use your signed-in CLI and **consume real model usage**. Run each separately. Claude uses Haiku and Codex uses GPT-6 Luna at low effort. The regular checks and `--providers` skip both tests.

```sh
INITD_LIVE_AGENTS=claude cargo test --locked --lib signed_in_claude_agents -- --ignored --nocapture
INITD_LIVE_AGENTS=codex cargo test --locked --lib signed_in_codex_agents -- --ignored --nocapture
```

Each test starts two agents in a temporary project and asks the parent to recall a random code before and after stopping one agent. Both shell scripts wait on the same release file. Only the surviving agent should write its completion file and return a result. Tests may fail if the model ignores the launch instructions or a requested model is unavailable.

### Preview the editor

To preview a multi-repository workspace on macOS, generate a disposable fixture. This also verifies the real Git diff for `demo/src/cart.ts` and produces a double-resolution `build/demo.png`. Run this from the repository root.

Use an empty folder the first time. Running the command again in a marked sample workspace replaces the sample repositories and their worktrees, including edits inside them. Files beside those repositories stay in place.

```sh
mkdir -p build
fixture=$(mktemp -d "$PWD/build/sample-XXXXXX")
scripts/fixture.sh "$fixture/workspace"
INITD_PREVIEW_FIXTURE="$fixture/workspace" sh scripts/check-rust.sh --previews
```

---

[Manual](README.md) · [Credits and licensing →](credits.md)
