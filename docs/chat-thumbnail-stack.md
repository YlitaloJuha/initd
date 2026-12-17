# Chat thumbnail stack

Design proposal for the Rust app, following the 0.2.4 renderer update.

A reader should be able to find a screenshot or output while reading the conversation, open it and return to exactly the same line. Keep the stack inside the transcript viewport, below the header and above the composer. It shares the chat’s scroll position and has no independent scrollbar, divider or resizable pane.

## What the reader sees

- With zero files, hide the stack and count. With one file, show a single upright preview. For several, overlap the edges vertically with a small alternating tilt. Keep chronological order. Bring the file from the turn being read forward and straighten it. Keep images beside their original message too.
- As the reader scrolls, follow the message crossing a point about two fifths down the visible chat. Hold the last file-bearing turn through text-only messages. At the bottom follow the latest file. Keep the stack stable until the active message changes. Scrolling over a card scrolls the chat.
- Hover or focus lifts a card and reveals the name, sender and source turn. A click or Enter previews the file. Left and Right navigate, Escape restores the original position and focus. **Go to message** explicitly scrolls to the source turn. Preserve existing image annotation and workspace file actions.
- On a wide chat the header count toggles visibility without changing line breaks. When there is insufficient spare space, use a small overlapping group at the source message and let the header count open the same preview navigator. Base this decision on the chat viewport, including when a file, terminal, browser or Duet occupies space.
- Keep drafts by the composer. Transfer their references into the sent turn once, in order. New outputs update the count immediately. If reading older turns, show a discreet **New file** jump action and leave the reader in place. Keep distinct references when two turns reuse the same file.
- Use real image thumbnails. For source files and documents show type and readable filename. Use a first-page preview only if a safe local decoder is available. Show missing items as unavailable. Never fetch a remote preview just to fill a card.

## Implementation order

1. In `src/ui/chat.rs` and `src/ui/palette.rs`, route the media count and search command to the stack. Remove the `Tab::Media` route and its list in `src/ui/panels.rs` when parity is covered. Leave Files and Agents independent. Preserve any saved legacy selection by falling back to Files.
2. Build an ordered index from `Entry.files` and draft references, scoped to a session. Use the source entry and file ordinal for identity. Update only on attachment or history changes. In `src/ui/transcript.rs`, capture visible message bounds during normal layout and resolve the reading position. Reuse those bounds for jumps, loading earlier history when needed.
3. Draw within the unused right margin. Start with roughly 100 × 72 point cards, with a minimum exposed target of 24 points. Use a bounded window around the active group and earlier/later counts if the files exceed available height. Keep hit regions stable as cards lift. Suppress animation with reduced motion. Do not schedule continuous paints at rest.
4. Reuse the background loader in `src/ui/paint.rs`. Decode visible cards and one neighboring item only, sharing the existing two-worker limit. Replace the whole-cache clear at 64 textures with least-recently-used eviction. Never decode, stat files or read documents in a scroll handler. Validate paths through the existing open-file checks.
5. Update the session activity test and add coverage for stacked hit regions, keyboard navigation, scroll anchoring, new outputs, repeated names, draft removal, unavailable files, previous history, narrow chat, session changes and Duet. Confirm closing a preview restores the exact source position.

## Acceptance checks

- Recreate four inputs and seven outputs. Browse all eleven in the transcript. Toggling the stack must leave the sidebar selection, composer, line wrapping and scroll position unchanged.
- Test zero, one, eleven and two hundred files at 790 × 570 and on a high-density wide display. Check draft edits, narrow split views, a streaming reply and arrival of a file while reading earlier messages.
- Compare the same native scroll run with the stack hidden and visible. Measure presented frame times, including the 95th percentile. Target less than 1 ms additional CPU work per frame and no dropped frames caused by thumbnail decoding. Check 60 Hz and 120 Hz separately.

The separate interactive HTML study uses sample content and simulated file arrivals. Its documents illustrate the interaction. The desktop implementation must keep existing file access and preview safeguards.
