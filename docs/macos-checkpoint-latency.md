# Native Mac checkpoint phases · 20 December 2026

Tested application revision `3aaf9be` on the development Apple Silicon Mac. This bounded experiment measures checkpoint latency under disk contention.

**Reproduction.** Instrument a disposable locked release build in the native eframe loop. Give each run an empty home, profile and project. Disable provider polling and news, supply synthetic installation records and finish the test turn immediately after the real dispatch save, before any provider can launch. Seed 20 sessions with 250 text rows and one draft image path each. Edit the active draft on 2,400 updates, force a due save every fifth update, add history on 10, 30, … and enqueue turns on 20, 40, … through 2,400. Request native close and allow the close handler to finish. An independent thread requests repaint every 8 ms. Writers each rotate through a private 32 MiB file in 256 KiB blocks with F_FULLFSYNC and a 3 ms pause per block. Compare within this series.

Buffer monotonic timestamps in memory and emit after the close save. Exclude the first 20 updates. Time dispatch from just before save_now and other history from entry to append_log through Store::save return. Close is separate. The busy writer can defer dispatch and combine history with a later checkpoint, so counts vary. Repaint wait measures the oldest recorded request to the next update, including any overlapping render. It does not measure screen presentation or keystroke latency.

| Writers | Checkpoint | Count | Median ms | p95 ms | Max ms |
| ---: | --- | ---: | ---: | ---: | ---: |
| 0 | Dispatch | 119 | 14.65 | 21.98 | 24.53 |
| 0 | Other history | 99 | 14.83 | 23.84 | 35.18 |
| 3, pooled over three runs | Dispatch | 356 | 54.61 | 77.15 | 99.07 |
| 3, pooled over three runs | Other history | 287 | 55.29 | 78.51 | 97.79 |
| 6 | Dispatch | 117 | 87.36 | 149.05 | 207.46 |
| 6 | Other history | 9 | 131.96 | 155.04 | 155.04 |

**Attribution.** With three writers the longest queued wait was 93.62 ms during a 99.07 ms dispatch. The longest update gap was 100.97 ms around a 97.79 ms history save. With six writers 40 dispatches and six standalone history saves exceeded 100 ms. Few history saves ran separately under that load. The longest dispatch coincided with 206.48 ms queued and 211.42 ms between updates. Across all five trials, updates without a synchronous save took at most 1.35 ms inside the instrumented update, and the interval from update end to next update start peaked at 28.55 ms. This reproduces the blocking mechanism. Earlier local testing saw 450.61 ms dispatch and 235.35 ms history maxima. Those peaks did not recur.

| Slowest dispatch, six writers | Elapsed ms |
| --- | ---: |
| Log open and write, including setup | 6.76 |
| Log sync_data | 14.84 |
| Cursor update, new index staging and serialization | 7.50 |
| New index sync_all | 18.47 |
| Backup existence check and temporary file creation | 13.36 |
| Backup source validation and copy | 24.94 |
| Backup sync_all | 20.63 |
| Persist previous index | 47.53 |
| Persist current index | 53.44 |

These are elapsed intervals including scheduling and descriptor cleanup. The two persist calls account for 100.97 ms together. The three explicit syncs account for 53.93 ms. Optimizing serialization alone would leave the main delay. On the six-writer close, 33.09 ms elapsed before log append, including the pending writer barrier and other frame work. Another 72.09 ms elapsed through save completion. Every final index parsed with 5,237–5,239 rows, matching the in-memory counts. At close the live desks held draft 2400 and one to three still-queued turns. Both index files parsed for every profile. This probe did not exercise provider execution, sidecar-heavy output, power loss or restart recovery.

**Decision.** Keep the current publication order and durable flushes. No low-risk local change was identified for the distributed waits. A responsive dispatch under blocked storage requires a decision on asynchronous dispatch semantics. A possible design would serialize immutable log, sidecar and index batches on one bounded writer. Reserve the turn visibly while saving. Keep draining existing jobs, coalesce only replaceable drafts and advance committed cursors only on success. Acknowledge the exact reserved turn before launching its provider. Define cancellation and close while publication is pending, including whether a published but unlaunched turn needs a compensating checkpoint. On failure retain the queued work, surface the error and retry from committed cursors. Keep the profile lock through shutdown. Gate any implementation on delayed and failed publication tests, cancellation races, backup and restart recovery, and matched native trials.

## Decision of 25 December 2026

Saving no longer holds up the window when a turn starts or ends, on any system. The design is the one sketched above, with one save in flight instead of a queue.

- **One batch.** The UI thread serializes the new rows, large results and index. A thread writes them in the old publication order, with the same flushes. The cursors and the desk change only once the index is published, so a failed batch is simply built again.
- **A turn waits for its message.** The chat shows the turn at once and it can be stopped, but the provider gets nothing until the cursor covers the message. If the save fails, the message leaves the history and the prompt returns to the front of the paused queue. This also covers follow-ups to background work and both participants of a group chat.
- **Still waited for.** Closing the window, steering, `/clear` ahead of a held queue, worktrees and Sleep settings save before they go on.

Median of 200 saves in a release build on the same Mac, idle, with 20 sessions of 250 rows and about 2 KB per new row: the UI thread was held up for 16.0 ms before and 0.17 ms after (p95 19.3 to 22.0 ms and 0.19 to 0.20 ms over three runs). The save itself still takes about 15.6 ms.
