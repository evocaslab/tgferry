---
id: B-261202-long-chats-type-filter-progress-pins
status: blocked
blocked_by: "evocaslab/tgferry#9"
requested: 2026-12-02
request: R-2612021044-2437
area: app
priority: 15
size: l
outcome: a transfer of a chat with 75,000+ messages picks one or two content types, shows what it will move without reading the whole history first, and shows phase, count, speed and time left throughout; checked on the owner's real long chat (baseline: the whole history is read before the plan, 75k+ messages)
---

# tgferry: long chats (75k+ messages), type selection, progress, favourite chats, About

Maintainer (2026-12-02, translated/condensed): must be able to select and deselect all types, by default all
deselected. A case with 75k+ messages is very hard to go through; can we filter by types, or optimise some other way?
A better progress bar and status for very long runs; other optimisations for long transfers; a "favourite"/"pinned"
mark for chats and the last selection saved; an "About"; maybe other optimisations.

## Read in the code (2026-12-02)

- `ContentFilter::all()` is the default ("move the chat"); the Transfer screen ticks every kind at first
  (`TransferScreen.vue`, the `kinds` checkboxes at about line 405). No select-all or clear-all control.
- The plan and the preview use `Account::messages(chat)` (`rust/crates/tgferry-core/src/traits.rs:86`), which reads
  **the whole history** before anything is filtered. That is the 75k problem: minutes of reading before the first move,
  all in memory. Cheaper calls already exist: `chat_counts` (Telegram's per-filter counters, two requests whatever the
  chat's size), `history_page` (a page, newest first) and `recent_messages`.
- Progress: one `<progress>` plus done/total, speed and time left once running (`TransferScreen.vue:512-524`). No
  phase (reading, planning, moving, deleting), no per-kind counts, no "resumed from N".
- An About tab exists (`AboutScreen.vue`, 42 lines); its content is not checked here.
- No favourites and no saved selection (no `localStorage` use in the Transfer screen; the recent-chats picker is the
  only memory).

## Plan

1. **Kinds control.** "Select all" and "Clear all" buttons; the default is **none ticked** (and the Start button is
   disabled with a plain hint until one is). The ticked set and the last source and destination chats are saved per
   account and restored on the next start (a small settings file next to the state file, never the session).
2. **Server-side filter instead of a full read.** For a chat above a threshold (default 5,000 messages, from
   `chat_counts`) the plan reads only the ticked kinds: one `messages.search` per kind with Telegram's matching filter
   (photos, videos, documents, voice, round video, music, gifs, links, ...), paged newest-first or oldest-first as the
   transfer order needs. Kinds with no Telegram filter (plain text, stickers if absent) read through the paged history
   walk. The preview shows counts from `chat_counts` at once and the exact plan when the pages are read, and the walk
   can be stopped. A fake-account test pins that the filtered read asks for pages of the ticked kinds only.
3. **Stream, do not hold.** Plan and move in pages (for example 1,000 at a time) with the position saved in the state
   file after each page, so memory stays flat and a stop costs at most one page; resume continues from the saved id.
4. **Range options for long chats.** Optional "from date" / "to date" and "newest N" limits next to the kinds (the
   limited plan code in `plan.rs` already has `limits`), so a 75k chat can be moved in slices.
5. **Progress and status.** Phase line (reading history, planning, moving, deleting moved ones), per-kind done/total,
   overall percent, speed (a moving average over about a minute, not the instant rate), time left, elapsed, last
   flood-wait with its end time ("waiting 38 s, Telegram rate limit"), counts of skipped duplicates and errors; the
   window title and the tray text carry the percent. A long run survives the window being hidden; a finished run ends
   with a summary and a "copy details" report (the existing `buildReport`).
6. **Other long-run safety.** Adaptive batch size after a flood wait; the delete-after-move step only for messages
   confirmed in the destination, in pages; a lock so two runs cannot share one state file; low-memory test with a fake
   account of 200,000 messages.
7. **Favourites.** A star on a chat in the picker pins it to the top of the recent list for source and destination
   (stored in the same settings file); a pinned chat survives a log out only if the account id is the same.
8. **About.** Check what the tab shows; it should carry the version and build, the licence, a link to the guide and
   the source, "not affiliated with Telegram", the settings and state folder paths with an "open folder" button, and
   a "copy details" button for a bug report. English and Ukrainian.
9. Guide (`docs/GUIDE.md`, `docs/GUIDE.en.md`) and the README updated in the same branch.

## Progress

- 2026-12-02 (autopilot): step 1 in part landed: default none ticked, Select all / Clear all, Start hint, last ticked
  types saved in `localStorage` (UI-only; a per-account settings file and the last chats are still open). Open: steps
  1 (settings file, last chats), 2-6 (server-side filter, streaming, progress, safety), 7, 8, and the real-chat run.

- 2026-12-02 (autopilot): step 2 in part landed: `Account::messages_of(chat, filter)` (default: read and filter) is the
  one read of the transfer run and the CLI, with a test. Open: the real client's per-kind `messages.search` override in
  `mtproto.rs` (needs a real account to check), the preview from counters, steps 3-9.

- 2026-12-03 (autopilot, R-2612030112-021f): step 8 in part landed: About shows licence, source address, the
  not-affiliated line and a bug-report "copy details" button (test `about.test.ts`). Open in step 8: an "open folder"
  button (needs a shell/opener permission the window does not have; the paths stay copyable) and the guide line.

- 2026-12-10 (autopilot): landed: reading phase label, per-type done/total, speed and time left over the last minute
  (`rate.rs`), last source and destination selected again. All types stay ticked by default (R-2612061721, replaces the
  "none ticked" of step 1). Left, waiting on the maintainer: a real long-chat run (evocaslab/tgferry#9), which
  also decides whether the per-kind server-side read (step 2) is still needed next to the paged copy; the "open folder"
  button of step 8.

## Not in scope

- Moving between two different accounts; a new transport. Changing the dedupe rule.

## Open

- Which Telegram filters map to the app's `ContentKind` list (check `telegram_map.rs`), and whether the `grammers`
  client exposes `messages.search` with each filter or needs a raw request.
- The threshold and page size defaults (5,000 and 1,000 are guesses): measure on the real chat.

## Done when

- Select-all, clear-all and the empty default are in; the choice and the last chats are restored (component tests).
- A fake chat of 75,000 messages with two ticked kinds plans without reading the other kinds (test), and the preview
  answers from the counters at once.
- Progress shows phase, per-kind counts, moving-average speed, time left and flood-wait state (component tests).
- Pinned chats and About changes are in; guide and README updated.
- The owner ran a real long-chat transfer by type and the result line (time to first move, peak memory) is recorded.
