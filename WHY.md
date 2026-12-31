# Why tgferry

tgferry moves messages that are already in one Telegram chat into another chat of the same account, picked by content
type. It is for a person who sorts their own chats, on their own computer, with their own Telegram `api_id`: a desktop
window in Ukrainian or English (and a command line built from source), a preview before anything is sent, a run that can
be stopped and continued, and, only if you turn it on and confirm the count, deletion of the moved messages from the
source. It is experimental (0.x releases).

## When not to use it

- To download media to disk, or to script forwarding by message links and exported lists:
  [tdl](https://docs.iyear.me/tdl/) is the better choice.
- To forward new messages as they arrive: [tgfwd](https://github.com/awdr74100/telegram-forwarder) is built for that,
  and [tgcf](https://github.com/aahnik/tgcf) has a live mode.
- To change text on the way (replace, header or footer, watermark): [tgcf](https://github.com/aahnik/tgcf).
- To back up a chat as local files: [Telegram Migrator](https://github.com/warl0ckwraith/telegram-migrator) has a
  `dump` command.
- To filter channels by keywords and send matches to other services:
  [Telezy](https://github.com/metimol/Telezy).

## Compared with

"Its page shows" means what the linked page says; it is not a claim that nothing else exists in that project.

| Tool | What it does better | What it does not do of this job | Pick it instead when |
| --- | --- | --- | --- |
| [tdl](https://docs.iyear.me/tdl/guide/forward/) | Forwards from message links and exported JSON files, routes and edits messages by expression, has a dry run | Its pages show commands: a chat is first exported with a filter, then the file is forwarded | You script forwarding, or choose messages by an expression |
| [tgcf](https://github.com/aahnik/tgcf) | Past and live modes, user or bot account, a web interface, plugins that filter, replace, caption and watermark | Its page shows a Python package with a web server or command line, not a desktop window; on Windows it names WSL-2 | You change messages on the way, or run it on a server |
| [Telegram Migrator](https://github.com/warl0ckwraith/telegram-migrator) | Moves a whole history and continues where it stopped; its `dump` saves messages and media, by date range | Its page shows a command line; the media type option is listed for `dump`, not for `transfer` | You move a whole chat, or want it as local files |
| [Telezy](https://github.com/metimol/Telezy) | Keyword and regular expression rules, media filtering, AI processing, pushes to other services | Its page shows rules for messages of chats you watch, set up with a bot token and Docker, not a one-off move | Matching messages should be sent on to other services |
| [tgfwd](https://github.com/awdr74100/telegram-forwarder) | Routes many chats to many, one binary; keeps a new message even if its source deletes it at once | Its page shows forwarding of messages as they arrive, not sorting of the history already there | New messages should be forwarded all the time |

Checked on 2026-12-31.

## What stays out

- Downloading and local backup: use tdl or Telegram Migrator, then work with the files.
- Live forwarding of new messages: run tgfwd or tgcf beside tgferry.
- Editing text or images on the way: tgcf.
- Keyword rules, AI summaries and notifications to other services: Telezy.

## Sources

- tdl: <https://docs.iyear.me/tdl/>, <https://docs.iyear.me/tdl/guide/forward/>,
  [export guide](https://github.com/iyear/tdl/blob/master/docs/content/en/guide/tools/export-messages.md),
  <https://github.com/iyear/tdl>
- tgcf: <https://github.com/aahnik/tgcf>
- Telegram Migrator: <https://github.com/warl0ckwraith/telegram-migrator>
- Telezy: <https://github.com/metimol/Telezy>
- tgfwd: <https://github.com/awdr74100/telegram-forwarder>
- What tgferry does: [README](README.md#current-state)
