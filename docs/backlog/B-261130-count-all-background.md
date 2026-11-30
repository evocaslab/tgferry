---
id: B-261130-count-all-background
status: todo
requested: 2026-11-30
request: R-2611301336-9a6b
area: ui
size: m
priority: 5
outcome: "Count all" on a long chat runs in the background with progress and a Cancel button, and a chat counted once is not read again while the app runs
---

# Count all in the background, cancellable, and kept per chat

Follow-up of `B-261130-chat-overview-fast`. The preview of a long chat now reads its history for 3 s and shows "at
least" counts; "Count all" sends `preview` with `full: true`, which reads the whole history in one blocking call
(the screen shows "Counting the whole chat..." with no progress and no way to stop it), and every later change of a
tick, a date or a limit reads the whole chat again.

## Plan

1. Keep the read history per source chat in the app (`App`), dropped on logout, on another account and after a
   transfer from that chat; `preview` and `plan_list` use it instead of reading again.
2. Make the full walk a background job (like the transfer: `history_page` page by page), with a status call that
   reports messages read so far, and a cancel command; the UI shows the running count and a Cancel button.
3. `plan_list` follows the same budget (today it still reads the whole chat).

**Done when.** A fake chat of 100 000 messages: "Count all" returns at once, the status reports growing counts until
complete, Cancel stops the walk (a test with a slow fake), and a second preview of the same chat does not read the
history again (counting fake). `just q-check` and `just app-e2e` pass.
