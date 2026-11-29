---
id: B-261129-activity-more-events
status: todo
requested: 2026-11-29
area: app
priority: 0
request: R-2611291501-efba
---

# Activity: show the events that still reach only the log file

The activity stream (`tgferry-app/src/activity.rs`) covers connect, login, chats, preview, plan, transfer (start,
planned, progress, per-item failure, end, pause, FLOOD_WAIT), retries, report, delete and settings. Still only in the
log file:

- the switch from forward to copy when a chat forbids forwarding (`ForwardRestricted` in `tgferry-core`): a Progress
  event "forwarding is not allowed here, copying instead" on the transfer's op;
- a panic caught by the panic hook (an Error event with a plain "the app hit an internal error, see the log file");
- the session file saved or removed on logout and the "stay logged in" choice (an Ok line).

The bar polls `activity` every 1 s while something runs and every 3 s otherwise; a Tauri event push would end the
polling, but needs the shell to emit (`app/src-tauri`) and a listener in `app/ui/src/api` — weigh it only if the poll
shows up in profiling.

**Done when.** Each of the three cases above appears in the activity panel in both languages, with a Rust test per
case in `activity.rs` or `commands.rs`, and `just q-check` passes.
