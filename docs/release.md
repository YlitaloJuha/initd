# Desktop release and recovery

The native verification workflow runs tests, package checks and isolated lifecycle tests. It has read-only repository access, no signing secrets and no deployment step. Record local verification on the exact release revision. Run the workflow on [standard GitHub-hosted runners](https://docs.github.com/en/billing/concepts/product-billing/github-actions) and verify each platform before promoting its artifacts. Keep a separate private record of the commit, version, toolchain, platform, SHA-256 files, signer, assessment results and acceptance runs. Never promote outputs from a failed job.

## Distribution gates

- Run the [build and verification checks](manual/building.md) on clean machines. For a Mac distribution build set INITD_MAC_IDENTITY to the exact Developer ID Application certificate name or fingerprint and INITD_NOTARY_PROFILE to an authorized notarytool keychain profile. Run `sh scripts/package-rust.sh mac-universal`. The latter setting explicitly submits both signed bundles to Apple. The inner payload is stapled before embedding. Without the profile, signing alone is for testing. Without either setting packages are ad hoc. Validate the final downloads and run offline on Intel and Apple Silicon.
- Ship Windows packages unsigned for this release. Omit the optional signing flags. Label downloads as unsigned and publish the SHA-256 digest for each artifact. A matching digest checks file integrity against that reference. Windows cannot verify the publisher. Keep Windows security protections enabled.
- Run `scripts/installer/test-windows.ps1` using the same architecture and compiler. Exercise each downloaded installer on clean ARM64 and x64 machines, including repair, upgrade and removal. Test WebView2 absent and present, clipboard, ConPTY, DX12 and the Parallels fallback.
- Go through the [hand test](notification-checks.md#hand-test) and the [release check](notification-checks.md#release-check) for notifications on macOS and on Windows 10 and 11. Automatic tests never show one.
- With account approval run the ignored signed_in_codex_chat and signed_in_codex_agents tests with INITD_LIVE_CHAT and INITD_LIVE_AGENTS set to codex. Repeat with claude on a Mac. Run corresponding interactive scenarios on Windows. Run the [group chat checks](provider-compatibility.md#group-chat) in both directions. Test disconnected streams, denied and late approvals, Stop and restart. Compare files, usage and child processes. Retain sanitized results only.

## Containment and recovery

1. Stop promotion and identify affected digests and versions. Preserve the installer, errors and unsent drafts. Quit the app before copying the whole data folder including both indexes, history, sidecars, media and any legacy workflow records. Back up project files independently. Protect backups as private material.
2. For older installations with an interrupted workflow copy, keep the matching `workflows/*.pending` folder. Compare changes.json with the current files using the original ordered roots and the zero-based record index. Each N.before contains original bytes for an existing file. A missing before value means the file was new. Compare SHA-256 digests, permissions and newer user edits. Reconcile manually in a separate copy. Never blindly replay a deletion. Move the pending folder to a secure archive only after reconciliation, then verify the recovered project manually.
3. Prefer a higher-version corrected build. Setup refuses a downgrade. Never edit installed version fields. For emergency rollback test the previous trusted installer and a complete matching pre-upgrade backup on an isolated machine first. Disconnect external services, pause schedules and inspect queues. Verify saved drafts, attachments, chat history and paused queues. Do not mix indexes and log generations.
4. If restoration is approved, keep current data separately, uninstall the faulty program, restore the compatible closed profile and install the verified compatible build. Reconcile newer work manually. Confirm project sentinels, account state and no duplicate turns before reconnecting. Record the outcome and repeat the original failure case before lifting the hold.

## Maintenance review

Review ttf-parser through egui's font stack before each release. Test upstream updates against glyph rendering and text measurement. Keep calendar compatibility tests when updating Jiff. Review zbus_names, zvariant and zvariant_derive against each target tree. Re-run cargo audit without suppressions and record each advisory decision.

### 0.3.1 review on 1 January 2027

At `f3a23ef`, the 456 locked dependencies had no known vulnerability matches in the RustSec audit. Updating zbus and zvariant resolved the four earlier advisory matches. The normal and build dependency trees for Apple silicon, Intel Mac, Windows x64 MSVC and Windows ARM64 MSVC were unchanged.

Four maintenance warnings remain. All four targets still use ttf-parser 0.25.1 through the font stack. Recheck upstream support before changing font handling. None of these target trees contained zbus_names 4.3.5, zvariant 5.15.3 or zvariant_derive 5.15.1. Reassess them before changing target platforms or features.

### 0.2.14 review on 19 December 2026

At `cade6e5`, cargo-audit 0.23.0 reported four unmaintained packages and no known vulnerability matches in 448 packages. The five release target trees were macOS ARM64 and x86_64, Windows ARM64 and x64 MSVC, and Windows ARM64 GNU LLVM. Recheck before promotion and after any lockfile or target change. Keep warnings visible.

- [ttf-parser 0.25.1](https://rustsec.org/advisories/RUSTSEC-2026-0192.html) reaches all five through epaint, ab_glyph and owned_ttf_parser. No patched version was listed. Retain the locked stack for this candidate and track an upstream migration. The font setup in `src/ui/theme.rs` uses bundled and system fonts. Revisit this decision before accepting user-supplied fonts or if a security advisory appears.
- [zvariant 5.15.1](https://rustsec.org/advisories/RUSTSEC-2026-0370.html), [zbus_names 4.3.5](https://rustsec.org/advisories/RUSTSEC-2026-0371.html) and [zvariant_derive 5.15.1](https://rustsec.org/advisories/RUSTSEC-2026-0372.html) were absent from the five normal and build dependency trees. Retain the lockfile entries and reassess if shipping another target or changing features.

### Provider installers

For each provider installer change, fetch the exact HTTPS URL from src/provider/setup/installer.rs without executing it. Review redirects, script differences and vendor provenance independently. Compute SHA-256 over the downloaded bytes, update the matching digest only after review, then run the installer tests and compare all four downloads. Never accept a mismatch automatically. The pins cover the bootstrap scripts only. Review their downstream package verification separately.

## Public repository settings

1. Confirm the approved version and commit. Review changes to fixtures, account identifiers, licensing and release evidence. Scan for secrets and run Cargo audit with current advisories.
2. On GitHub, verify private vulnerability reporting and test the link in [SECURITY.md](../SECURITY.md). Enable the dependency graph, Dependabot alerts and security updates, secret scanning and push protection where available. Review Actions permissions, fork approvals and environment secrets.
3. Pushes to main and pull requests trigger **Desktop verification**. Public pull requests also run dependency review. Once all jobs pass, protect main against force pushes and deletion and require pull requests and the verified checks.
4. Select GitHub Actions as the Pages source, restrict the github-pages environment to main and manually run **Publish landing page** on main after deployment approval. The workflow uploads only the website directory. Test the returned URL, set the repository website and check the download buttons as a signed-out visitor. Repeat the deployment after updating links.

## Website and README downloads

Preview links with `python3 scripts/prepare-downloads.py <installer-directory>`. The script expects the universal Mac setup ZIP and both Windows setup EXEs with their original filenames. It uses the Cargo version and a GitHub release tag of `v<version>`. Include the Mac universal .sha256 file and both .exe.sha256 files generated by the packaging scripts. The script checks each installer against its matching SHA-256 entry. Independently verify the provenance of those files and obtain release approval. Run `python3 scripts/check-publication.py` to check internal website links and exercise the download templates with disposable files.

Add `--write` to replace the two download sections locally. Review the diff and verify all three assets and the release notes are available before making the links public. The script makes no network requests and publishes nothing.
