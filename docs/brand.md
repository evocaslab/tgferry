# Brand book: tgferry

tgferry is a desktop app and command line of EvoCASLab that moves messages between two chats of one Telegram
account, by content type. Colours, the name and the mark live in [`brand/brand.yaml`](../brand/brand.yaml); no other
file defines them. Formerly named `tg-media-move` (renamed 2026-11-29: [decision](decisions/D-261129-name-tgferry.md)).

## Name

**tgferry**, always lower-case, one word, in text and in code (`tgferry`, `tgferry-cli`, `tgferry-core`). A ferry
carries cargo from one shore to the other and comes back for more; tgferry carries messages from one chat to another,
a batch at a time, and picks up where it stopped. "tg" says which network the chats live on.

## Telegram and third-party naming

tgferry is an independent tool built on the Telegram API with the user's own `api_id`. It is not made, endorsed or
supported by Telegram.

- Never use "Telegram" as the app's name or the first word of it; "for Telegram" or "a Telegram account" in a
  description is fine.
- Never use the Telegram logo, the paper plane or Telegram's blue in the mark, the icons or the screenshots' chrome.
- Write once, near the top of public pages (README, release notes, a store listing), that tgferry is not affiliated
  with Telegram.

## Audience

People who keep years of photos, videos and files in Telegram chats and want to move part of them to another chat
(a saved-messages archive, a new channel, a family group) without scripts and without giving their account to a
third-party service.

## Mission

Let the owner of a Telegram account move messages of chosen types from one of their chats to another, with a preview
first, resume after a stop, and without handing keys or the session to anyone else.

## Vision

Moving years of photos, videos and files between chats is as plain and safe as looking at them.

## Values

1. **The source is never changed** unless the user asks to delete, with the count in the confirmation.
2. **Dry run first.** Every transfer shows what will move before anything moves.
3. **Keys stay home.** `api_id`, `api_hash`, the session and login codes stay on the user's computer and never reach
   a log.
4. **Resume, never repeat.** A stop or a rate limit pauses; the next run moves each message exactly once.

## Tagline

Ferries messages between your chats. (Ukrainian: "Переправляє повідомлення між вашими чатами.")

## Voice

Plain and exact, short sentences, no hype. Name the chat, the content type and the count.

| Do | Do not |
| --- | --- |
| "42 photos will move from Archive to Family" | "Supercharge your Telegram!" |
| Write the name lower-case: tgferry | Write TgFerry, TGFerry, Telegram Ferry |

## Logo rules

- The mark is [`assets/logo.svg`](../assets/logo.svg): a white ferry hull carrying an amber message bubble over a
  light wave, on a deep teal rounded square. It is the master of every app icon (`cargo tauri icon assets/logo.svg`)
  and of `app/ui/src/assets/logo.svg`.
- Keep the 512 viewBox and the 64 unit margin; do not recolour it with Telegram's blue or add a paper plane.
- Next to the mark, write the word "tgferry" in the body font.
