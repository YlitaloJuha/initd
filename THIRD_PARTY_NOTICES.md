# Third-party credits and notices

These credits describe integrations, adaptations and design references in initd. The linked licenses apply to their respective projects. First-party code is covered by the [MIT license](LICENSE). Third-party works and provider marks remain subject to their own terms.

## Microsoft projects

| Project | How initd uses it | Upstream notice |
| --- | --- | --- |
| [FreeHand](https://github.com/microsoft/FreeHand) | The optional FreeHand mode adapts the minimal instruction approach for the installed CLIs. | [MIT](licenses/FreeHand.txt) |
| [SkillOpt](https://github.com/microsoft/SkillOpt) | The Rust [Sleep engine](docs/sleep-engine.md) adapts the SkillOpt-Sleep workflow and held-out checks. | [MIT](licenses/SkillOpt.txt) |
| [MarkItDown](https://github.com/microsoft/markitdown) | Optional document conversion invokes a separate local installation. Its readers have their own dependencies. | [MIT](licenses/markitdown.txt) |
| [Visual Studio Code source](https://github.com/microsoft/vscode) | The Claude mark uses a mask derived from the provider icon supplied with the [VS Code distribution](https://code.visualstudio.com/license). See [asset provenance](assets/providers/README.md). | [MIT for the source repository](licenses/vscode.txt). Check the mark separately. |

## Fonts, names and marks

[Inter](https://github.com/rsms/inter) supplies the regular and medium interface faces. The bundled Latin subsets use the [SIL Open Font License 1.1](licenses/Inter.txt). [Lucide](https://lucide.dev/) supplies the toolbar icons, including work from Feather. The [ISC and MIT notices](licenses/Lucide.txt) cover this subset. See the [font sources](assets/fonts/README.md).

[Noto Emoji](https://github.com/googlefonts/noto-emoji) supplies the emoji under the [SIL Open Font License 1.1](licenses/NotoEmoji.txt). initd carries a reduced and changed copy.

JetBrains Mono is distributed under the [SIL Open Font License 1.1](assets/fonts/OFL.txt). The desktop app displays the notice in **Settings → About**. The website includes the [same notice](website/assets/OFL.txt).

The OpenAI mark is based on the [Simple Icons](https://simpleicons.org/) asset. The Claude and OpenAI marks identify the selected provider. Product names and trademarks belong to their respective owners. These acknowledgements imply no sponsorship or endorsement.

## Data

The [public suffix list](https://publicsuffix.org/) tells which part of an address names a site. The app carries a [shortened copy](assets/site-endings/README.md) under the [Mozilla Public License 2.0](licenses/public-suffix-list.txt).

The browser blocks ads and trackers with domains from [EasyList and EasyPrivacy](https://easylist.to/) by the EasyList authors. The app carries a [changed copy](assets/blocklist/README.md) under [Creative Commons Attribution-ShareAlike 3.0](licenses/EasyList.txt). The code of initd stays under its own license.

## References

[CodeGraph](https://github.com/colbymchenry/codegraph) informed the design of the local code index and was used for a separate comparison. initd implements its own index in Rust and ships no CodeGraph code or binaries.

[T3 Code](https://github.com/pingdotgg/t3code) informed the desktop menus, usage view and [provider compatibility review](docs/provider-compatibility.md). The optional replay tests read fixtures from a separate checkout. The marketing site takes design inspiration from [JetBrains](https://www.jetbrains.com/idea/) and [T3 Code](https://t3.codes/). The editor screenshots use a synthetic project and example messages.

## Desktop dependencies

The Rust app uses [egui and eframe](https://github.com/emilk/egui) and other packages recorded in [Cargo.lock](Cargo.lock). The macOS browser uses WebKit. The Windows browser uses [Microsoft Edge WebView2](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/distribution). Review license notices for the exact target and package before distributing a release.

## Maintaining release notices

The [installer text](licenses/THIRD-PARTY.txt) covers the union of normal, build and procedural macro packages on Apple Silicon and Intel macOS, Windows ARM64 and x64 MSVC, and Windows ARM64 GNU/LLVM. It includes alternatives and platform-specific entries. A listed component may be absent from an individual binary. The [generator](scripts/release-notices.py) groups identical license texts and maps every package version to its notices.

1. From the repository root, run `python3 scripts/release-notices.py` with Python 3.9 or later and the pinned Rust toolchain. Cargo may need to download locked sources for the other targets. The generator does not build or run them.
2. Review the diff, especially new or changed crate license expressions, bundled assets, source links, SDK binaries and any license files below the crate root. Add missing material under `licenses/supplements` and update the generator. Review native runtime terms separately. A checksum match verifies file consistency only.
3. Run `python3 scripts/release-notices.py --check`. Commit the reviewed input files, generated text and `licenses/release.sha256` together. The packaging scripts check these hashes before building. Keep both notice files when copying or repackaging the distribution.
4. Run `python3 scripts/installer/test-packaging.py` from the repository root to exercise the GNU archive with simulated Cargo output. Pass the macOS setup ZIP as the argument to compare the notices in setup and its nested app. On Windows run `scripts/installer/test-windows.ps1` after packaging to check install, repair, update and removal in an isolated folder.

### Supplemental sources

- [Tree-sitter](https://github.com/tree-sitter/tree-sitter/blob/v0.25.10/LICENSE) and the [TypeScript and TSX grammar](https://github.com/tree-sitter/tree-sitter-typescript/blob/v0.23.2/LICENSE) supply the two MIT texts absent from the crate roots. The runtime also includes [ICU headers and their notice](https://github.com/tree-sitter/tree-sitter/tree/v0.25.10/lib/src/unicode). The Go, Python and Rust grammars and the language bindings supply their own MIT texts.
- [Microsoft.Web.WebView2 1.0.3800.47](https://www.nuget.org/packages/Microsoft.Web.WebView2/1.0.3800.47) supplies LICENSE.txt and NOTICE.txt. The ARM64 DLL and ARM64 and x64 static loaders matched the binaries in webview2-com-sys 0.39.1. The separately installed browser runtime has its own terms.
- [Inno Setup](https://jrsoftware.org/files/is/license.txt) supplies the Windows setup license. Preserve its built-in credits.
- [AccessKit](https://github.com/AccessKit/accesskit/tree/0b6901a8c8e6fb1cb5a2dc7c19dc7bee1cc5ad09) supplies MIT, Apache and Chromium notices. [egui](https://github.com/emilk/egui/blob/44cdd653e2317d300fb8a6c9c36b03f23991e803/LICENSE-MIT) supplies its workspace MIT license. The texts for Hack, Ubuntu Light and the emoji icon font come from [epaint_default_fonts 0.33.3](https://crates.io/crates/epaint_default_fonts/0.33.3), which supplied these fonts. The JetBrains Mono text is in the font asset directory.
- [objc2](https://github.com/madsmtm/objc2/blob/4fc083f1c6d6784577e38b0ee8dbd344481e2fd2/LICENSE.txt) supplies the Steven Sheldon MIT text, also used for his MIT-licensed [dispatch](https://github.com/SSheldon/rust-dispatch/tree/82d6c7a5b75dc0c71c3f46f87bb6c16a476f7748) crate, which declares its license without including a separate file. See [objc2’s SDK note](https://github.com/madsmtm/objc2/blob/7b1abfd750a2cacaea71d6a56ecfb83cb7de560b/LICENSE.md).
- Other workspace texts come from [clipboard-win](https://github.com/DoumanAsh/clipboard-win/blob/a71229f8eab05000491982a0e6b4b3e66b3e0c6c/LICENSE), [gl-rs](https://github.com/brendanzab/gl-rs/blob/ea503e8d5fb6d73c6030e6191ce738cd3bf3433e/LICENSE), [profiling](https://github.com/aclysma/profiling/blob/8271551172eb6fa4cba47369aedd93790c623df9/LICENSE-MIT) and [webview2-rs](https://github.com/wravery/webview2-rs/blob/edc2caf886175ccaebe86078c9cfe1ae2a187328/LICENSE). The CC0 text for hexf-parse comes from [SPDX](https://spdx.org/licenses/CC0-1.0.html).
