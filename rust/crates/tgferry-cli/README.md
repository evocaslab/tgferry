# evocaslab-tgferry-cli

The command line of [tgferry](https://github.com/evocaslab/tgferry): list the chats of one Telegram account with media
counts (a dry run) and copy media from one chat to another, with resume.

```bash
cargo install evocaslab-tgferry-cli --features mtproto --locked
```

It installs the `tgferry-cli` command. Without `--features mtproto` only `--demo` (a fake account, no network) works.

Before the first real run read
["First real run"](https://github.com/evocaslab/tgferry#first-real-run-the-account-owner-command-line-linux-or-windows).
The desktop app is not a crate: take it from the
[releases](https://github.com/evocaslab/tgferry/releases).

A third-party tool, not affiliated with Telegram. Licence: MIT OR Apache-2.0.
