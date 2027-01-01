# tgferry

Moves messages between two chats of your own Telegram account, sorted by type: only the photos, only the files, or all.

Status: experimental (0.x). The window works with a real account.

You pick a source chat, a destination and the types, read a preview of what would move, then start. tgferry waits when
Telegram asks it to, and after a stop it goes on where it was. The source stays as it is, unless you tick "delete" and
confirm the count. Ukrainian and English; Windows and Linux.

## Install 📦

Nothing to install: download the archive from the
[latest release](https://github.com/evocaslab/tgferry/releases/latest), check it, unpack it and run `tgferry`.

```bash
sha256sum -c tgferry-*-linux-x86_64.tar.gz.sha256
tar xzf tgferry-*-linux-x86_64.tar.gz      # then run ./tgferry from the unpacked folder
```

- **Linux** needs WebKitGTK 4.1 (`libwebkit2gtk-4.1-0` in current Ubuntu and Debian).
- **Windows** needs the Microsoft WebView2 runtime, which Windows 11 has.
- The builds are **unsigned**. Windows shows "Windows protected your PC" on the first start: choose "More info", then
  "Run anyway". An antivirus may flag a new exe too. `gh attestation verify <archive> --repo evocaslab/tgferry` proves
  where the file was built.

## Use 🚀

Follow the guide for the window: [English](docs/GUIDE.en.md), [Ukrainian](docs/GUIDE.md).

To try the command line on a pretend account, without Telegram, from a clone with `just` and Rust:

```bash
just rust-cli list --demo
just rust-cli copy --demo --from 1 --to 5 --dry-run     # the plan only; add --kind photo for photos alone
just rust-cli copy --demo --from 1 --to 5
```

The last line it prints says what happened:

```text
finished: 12/12 done (12 forwarded, 0 re-uploaded, 0 failed)
```

With your real account: [the first real run](docs/command-line.md#first-real-run).

## Docs 📚

- [WHY.md](WHY.md): when another tool fits better
- [Command line](docs/command-line.md): keys, options, limits, waits, troubleshooting
- [SECURITY.md](SECURITY.md): what is kept on your computer, how to report a vulnerability
- [CHANGELOG.md](CHANGELOG.md): what changed in each release
- [Develop](docs/development.md): build, layout, releases; [ARCHITECTURE.md](ARCHITECTURE.md),
  [user stories](docs/user-stories.md), [decisions](docs/decisions/), [shared code](docs/shared-code.md),
  [needs](docs/needs.md), [brand](docs/brand.md)
- AI agents: [skills/tgferry/SKILL.md](skills/tgferry/SKILL.md) to run it, [AGENTS.md](AGENTS.md) to change it

## License 📄

[MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), your choice; not the name and the logo. tgferry uses the Telegram API
with your own `api_id`; it is not made, endorsed or supported by Telegram.
