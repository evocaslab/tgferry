---
id: B-261130-chat-overview-fast
status: todo
requested: 2026-11-30
request: R-2611301336-9a6b
area: ui
size: m
priority: 20
outcome: picking a chat with a long history shows within a few seconds that it has content (counts per kind, at least a lower bound) and its last few messages, so the user knows the right chat is selected; the full list and sizes load only on demand
---

# Chat overview: fast counts with a time limit, and a preview of the last messages

Maintainer (R-2611301336-9a6b, 2026-11-30): "If we have too many files or messages, we don't need to list all of
them. We need some small timeout, or another solution: just show that we have something (at least ...). Also show the
content of the few last messages, so I know the correct chat is selected. Maybe you can do other improvements."

Today `Account::chat_content` (`rust/crates/tgferry-core/src/traits.rs:76`) reads the whole history
(`messages(chat)`) to count and size each content kind, so a big chat keeps the user waiting before anything shows.

## Plan

1. **Counts without reading the history.** In the real client (`mtproto.rs`) answer `chat_content` counts from
   Telegram's per-filter counters (`messages.getSearchCounters` with the photo, video, document, voice, music, link
   filters; one request), not from the message list. Sizes are not in the counters: show them as "unknown" until asked.
2. **A time limit for anything that walks the history** (sizes, the full list): stop after a small budget (e.g. 3 s,
   a constant), and show what was found as a lower bound ("at least 1 240 messages, 3.1 GB so far ... Count all").
   The walk can continue in the background or on a "Count all" button; it can be cancelled.
3. **Preview of the last messages** when a chat is picked: the newest 5 (`recent_messages`, already bounded) with
   date, sender, kind icon, and a one-line text or file name; nothing downloaded. Shown above the counts.
4. **Other small wins (pick what fits; list the rest in the hand-back):** cache the counts per chat for the session;
   show the chat's photo/title/type and member count with the preview; a "last activity" date in the chat picker.

## Done when

- With the fake account seeded with a chat of 100 000 messages, picking it shows counts and the 5-message preview in
  under 1 s (test with a counting fake that fails if the full history is read for the overview).
- A history walk stops at the time budget and reports a lower bound marked "at least" (unit test with a slow fake).
- The real client gets counts from the per-filter counters (test against the request it builds; checked once with a
  real account on a big chat, timing in the hand-back).
- The preview shows the newest messages, oldest of the five first, without downloading any file (test).

## Not in scope

Changing what a transfer reads (a run still walks the whole selected history).
