# Chat thumbnails and agents

The thumbnail stack and the agent list live in the active conversation. Files and Git can stay open on the left. **Settings → Appearance** shows or hides each one.

## Thumbnails

- On a wide screen the thumbnails sit in the right margin. On a narrow chat or beside an editor, they overlap in a row above the transcript. The stack disappears when the conversation has no images.
- Only pictures (PNG, JPEG and WebP) join the stack. Code and other files a turn changed stay in the transcript and Git changes.
- Scroll over the stack to move the conversation. The highlighted image follows the message you are reading, and the cards stay where they are. When there are more images than fit, the visible set moves only when the highlighted image would leave it. A new image arriving while you read an older message can be reached with **New image**.
- Hover or focus a card to bring it forward. Select it to open the viewer. Use **Previous**, **Next** or the arrow keys to visit items beyond the visible cards. Escape closes the viewer. **Go to message** returns to the source turn and loads earlier history when necessary.
- Thumbnails cover draft attachments, sent inputs, live outputs and previous turns. An image mentioned in two turns has two destinations. Previews show the current file on disk. They do not reconstruct older contents.

## Agents

- Expand **Reasoning summary** above an answer to see the summary supplied by the provider. To revisit saved output, expand the step count beside the provider name, then select a step. **Copy output** copies the entire text across pages.

- The running turn shows its current action, elapsed time and failure count directly above the composer. Select the line to inspect steps. Hover for provider details and the last activity time. The provider name appears inline when it differs from the next draft. While the turn runs, the composer’s send button is **Stop**. Enter still opens local commands and Ctrl+Enter still queues the draft. **Reduce motion** replaces the spinner with a still dot and skips streaming fades. A Duet keeps its status and Stop at the top of the chat.
- The agent list has one line per agent: the provider’s icon, the agent’s name and how long it has been running. It also uses the chat’s type size. When the chat has a right margin, the list sits there above the thumbnails, drawn over the margin so agents coming and going never move the conversation. A narrower chat shows it above the running turn’s line instead. A provider waiting for background agents also has a line saying what it is doing. **Needs you** replaces the time when an agent waits for an answer.
- The square on the right stops that agent. On a provider’s own line it stops the provider and its agents in this session. Duet runs stop from their own controls.
- Finished agents, recent subsessions and the latest recorded run of each idle provider fold into one **N finished** line. A small margin shortens this to **N done**. Select the line to show or hide them.
- Select an agent to see its status and recent steps, with **Go to message** for a recorded run. Flick in the left rail opens the cross-session Agents view.

## Implementation and checks

The [session index](../src/ui/stacks.rs) follows append-only history and rebuilds the live and draft tail. [Card layout](../src/ui/stacks/cards.rs) limits work to the visible window. Card positions and hit regions depend only on the space, the number of images and the first card shown, so reading never reflows the stack. The [agent list](../src/ui/stacks/list.rs) shows at most five lines before it scrolls, and the engine records when each agent was first reported. [Preview loading](../src/ui/stacks/preview.rs) reads stored media or workspace images on a worker. Private Duet copies are excluded. [Thumbnails](../src/ui/paint.rs) share a two-worker limit and a 64-texture cache. No remote preview service is used.

The [tests](../src/ui/tests/chat_stacks.rs) cover a seven-image conversation, the agent list and its finished line, agent inspection, saved inputs, the 200-image scroll case, newly arriving images, earlier-history jumps and the 2× layout. The release benchmark compares CPU layout and tessellation with the stacks visible and hidden. GPU presentation and display refresh need a separate native check.

```sh
cargo test --locked --lib ui::tests::chat_stacks
cargo test --locked --release --lib stack_scroll_cost -- --ignored --nocapture
INITD_STACK_PREVIEW=1 INITD_SHOTS=stacks,stacks-light,stacks-small,stacks-retina,stacks-agent,stacks-preview,appearance,defaults cargo test --locked --lib previews -- --ignored --nocapture
```
