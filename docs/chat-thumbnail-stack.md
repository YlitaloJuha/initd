# Chat thumbnails and agents

In initd 0.2.5 the two stacks live in the active conversation. Files and Git can stay open on the left. The agent and image counts in the chat header hide or show each stack independently. These preferences are also under **Settings → Appearance**.

## Using the stacks

- On a wide screen the agent cards sit above the thumbnails in the right margin. On a narrow chat or beside an editor, the cards overlap in a row above the transcript. A stack disappears when it has no entries.
- Scroll over the right-hand stack to move the conversation. The highlighted file follows the message you are reading. A new output arriving while you read an older message can be reached with **New file**.
- Hover or focus a card to bring it forward. Select it to open the viewer. Use **Previous**, **Next** or the arrow keys to visit items beyond the visible cards. Escape closes the viewer. **Go to message** returns to the source turn and loads earlier history when necessary.
- File cards cover draft attachments, sent inputs, live outputs and previous turns. A file mentioned in two turns has two destinations. Previews show the current file on disk. They do not reconstruct older contents.
- Agent cards show current activity, requests for your input and recent subsessions. The latest recorded run of each idle provider stays available with its outcome and saved step names. Stop controls are available for live jobs where supported. Flick in the left rail opens the cross-session Agents view.

## Implementation and checks

The [session index](../src/ui/stacks.rs) follows append-only history and rebuilds the live and draft tail. [Card layout](../src/ui/stacks/cards.rs) limits work to the visible window and keeps hit regions stable as cards lift. [Preview loading](../src/ui/stacks/preview.rs) reads local workspace files or stored media on a worker. Private Duet copies are excluded. [Thumbnails](../src/ui/paint.rs) share a two-worker limit and a 64-texture cache. No remote preview service is used.

The [tests](../src/ui/tests/chat_stacks.rs) cover an eleven-file conversation, agent inspection, saved inputs, the 200-file scroll case, newly arriving files, earlier-history jumps and the 2× layout. The release benchmark compares CPU layout and tessellation with the stacks visible and hidden. GPU presentation and display refresh need a separate native check.

```sh
cargo test --locked --lib ui::tests::chat_stacks
cargo test --locked --release --lib stack_scroll_cost -- --ignored --nocapture
INITD_STACK_PREVIEW=1 INITD_SHOTS=stacks,stacks-light,stacks-small,stacks-retina,stacks-agent,stacks-preview,appearance,defaults cargo test --locked --lib previews -- --ignored --nocapture
```
