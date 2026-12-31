# evocaslab-tgferry-core

The library behind [tgferry](https://github.com/evocaslab/tgferry): move chat content between two chats of one Telegram
account. Plan, content filter, dedupe, resume, rate-limit backoff and the transfer loop sit behind an `Account` trait, so
tests run on fakes without a network.

The Rust crate name is `tgferry_core`:

```toml
[dependencies]
tgferry-core = { package = "evocaslab-tgferry-core", version = "0.2" }
```

The feature `mtproto` (off by default) adds the real Telegram client.

A third-party tool, not affiliated with Telegram. Licence: MIT OR Apache-2.0.
