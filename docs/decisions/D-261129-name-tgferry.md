---
id: D-261129-name-tgferry
status: accepted
date: 2026-11-29
reopen_when: a trademark or platform complaint about the name, or the app grows beyond Telegram
---

# Rename tg-media-move to tgferry and publish from a fresh history

## Context

The repo goes public. The working name `tg-media-move` described an early "copy media" tool, not what it does now
(move messages of chosen types between two chats), and the old history held a secret-scanner hit and personal commit
identities that a public repo must not carry. Telegram's third-party guidance asks apps not to use "Telegram" as their
name and not to look like an official client.

## Considered options

| Option | Fits | Cost | Hard to undo | Evidence |
| --- | --- | --- | --- | --- |
| **Rename to tgferry, fresh public repo, old repo kept private and archived as `tg-media-move-history`** (chosen) | yes: a short product name, a clean history | one rename sweep; old links redirect only to the archive | no: the archive keeps every commit | the maintainer's answer (2026-11-29), the go-public check |
| Keep the name, rewrite the old history | partly: the name stays a description | a history rewrite, every clone breaks | yes | none |
| Keep the name and the history, publish as is | no: the check fails on history and identities | none now | yes: a published secret stays published | `repos-public-ready` |

## Decision

In the context of a desktop tool for Telegram going public, facing a descriptive working name and a history that must
not be published, we chose the name tgferry and a fresh repository over a history rewrite or publishing as is, to
achieve a clean public start under a name that is not Telegram's, accepting that the first public commit has no
history (the old one stays in the private archive).

## Consequences

- Good: the crates, binaries (`tgferry` window, `tgferry-cli`), folders and environment variables (`TGFERRY_*`) carry
  one name; the app moves the old `tg-media-move` folders to the new ones once, so a saved session survives.
- Bad: the old `TG_MEDIA_MOVE_*` variables stop working; links to the old repo point at a private archive.
