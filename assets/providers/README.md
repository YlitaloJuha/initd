# Provider marks

White 128 × 128 masks of each provider's own mark. `src/ui/art.rs` tints them: Claude in its brand orange, the OpenAI mark (shown for Codex) in the text colour.

| File | Source |
| --- | --- |
| `claude.png` | Claude spark, `model-provider-claude.svg` as shipped with Visual Studio Code. See the [upstream SVG](https://github.com/microsoft/vscode/blob/efda38e70c05a91a89e6d8261990aa2463b935bd/src/vs/workbench/contrib/chat/browser/widget/chatContentParts/media/model-provider-claude.svg) |
| `openai.png` | OpenAI blossom from [Simple Icons](https://simpleicons.org/) (`icons/openai.svg`) |

To regenerate, fill each SVG path with white on a transparent page, render it at 256 × 256 (for example with a headless Chromium browser), scale it to 128 × 128 and keep only the alpha. The marks are trademarks of their owners and only identify the provider a chat uses.
