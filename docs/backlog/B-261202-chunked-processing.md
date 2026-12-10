---
id: B-261202-chunked-processing
status: todo
requested: 2026-12-02
request: R-2612021047-04af
area: app
priority: 15
size: m
depends_on: [B-261202-long-chats-type-filter-progress-pins]
outcome: a run on a very long chat works in chunks: memory stays flat, a pause or stop lands on a chunk boundary, and one failed chunk never stops the run; checked on a fake account of 200,000 messages
---

# tgferry: process long transfers in chunks

Maintainer (2026-12-02, R-2612021047-04af): "tgferry. Maybe also use something like processing in chunks." Part of the
long-chat work in [B-261202-long-chats-type-filter-progress-pins](B-261202-long-chats-type-filter-progress-pins.md)
(its plan step 3 streams in pages); this item is the chunk as the unit of work from start to end.

## Plan

1. A chunk is: read one page of the ticked kinds, plan it, move it, record it in the state file, then the next page.
   Size is a setting (default 500 to 1,000; measure on the real chat); it never holds more than one chunk in memory.
2. The status shows "chunk 12 of about 75" (estimated from the counters) beside the per-kind counts.
3. A chunk that fails is retried alone with backoff, then skipped and listed in the final report; the run continues.
   A flood wait pauses between chunks, shrinks the next chunk, and shows the wait end time.
4. Pause and stop take effect at a chunk boundary (at most one chunk of work lost); resume starts at the saved
   position, so a crash costs at most one chunk. The state file records the last finished chunk and its message id.
5. Albums are never split across two chunks (`ALBUM_MAX` in `model.rs`): a chunk boundary moves to the album end.
6. Delete-after-move works per chunk, only for messages confirmed in the destination.

## Done when

- Test with a fake account of 200,000 messages: peak memory stays within a fixed bound, independent of the chat size.
- Tests: stop and resume at a boundary; a failing chunk is skipped with a report line; an album at a boundary is kept
  whole; a flood wait shrinks the next chunk.
- The guide describes the chunk size setting and what a skipped chunk means.
