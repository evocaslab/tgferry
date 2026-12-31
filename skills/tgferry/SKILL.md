---
name: tgferry
description: Use the tgferry command line to list the chats of a Telegram account and move messages between two of its chats by content type, with a dry run first. Use when a user asks to copy or move photos, videos, documents or other messages from one of their Telegram chats to another, or to try the tool on its demo account.
---

# tgferry

`tgferry-cli` moves messages between two chats of one Telegram account, by content type, with resume, dedupe and
rate-limit handling. The repo's rules for changing the code are in `AGENTS.md`; the structure is in `ARCHITECTURE.md`.

## Safety first

- Never ask for, type, read, store or print the user's `api_id`, `api_hash`, phone number, login code, two-step
  password or session file. `tgferry-cli login` prompts the user directly in their terminal; the user runs it themselves.
- Never open or copy files from the config or data folders (`credentials.yaml`, `sessions/`).
- Always run a dry run (`--dry-run`) and show the plan line to the user before a real copy. A real copy writes to the
  destination chat; confirm the chat ids with the user first.
- Start on the fake account (`--demo`) to learn the commands; it needs no login and no network.

## Build and run

From the repo root (needs `just` and `cargo`):

```bash
just rust-cli --help                     # the commands
just rust-cli list --demo                # chats of the fake account
just rust-cli copy --demo --from 1 --to 5 --kind photo --dry-run
```

The default build has no Telegram client: without `--demo`, `list` and `copy` stop with "the Telegram client is not
built in". The real client is the cargo feature `mtproto`; the user builds and logs in once:

```bash
cd rust
cargo run -p evocaslab-tgferry-cli --features mtproto -- login
```

After that, replace `just rust-cli` with `cargo run -p evocaslab-tgferry-cli --features mtproto --` (in `rust/`).

## Commands

| Command | What it does |
| --- | --- |
| `tgferry-cli paths [--json]` | Print the config, data, logs and cache folders. |
| `tgferry-cli list [--demo] [--counts] [--json]` | List chats: id, kind, message count, "protected". `--counts` reads every history for counts per type (slow). |
| `tgferry-cli login [--demo]` | Interactive login (the user types everything). Not for an agent to answer. |
| `tgferry-cli logout [--demo]` | End the session on Telegram and delete the local session file. |
| `tgferry-cli copy --from <id> --to <id> [options]` | Plan and copy messages; the source chat is never changed. |

`copy` options: `--kind <type>` (repeat; `text`, `photo`, `video`, `document`, `voice_note`, `audio`, `sticker_gif`,
`link`, `poll_or_location`, `other`; all when absent), `--since` and `--until` (`YYYY-MM-DD`, UTC), `--max-messages N`,
`--max-bytes N`, `--copy-without-label`, `--dry-run`, `--list` (with `--dry-run`: one line per unit),
`--report FILE.json|.csv` (after a real run), `--state-file PATH`, `--demo`.

## Reading the output

- `--json` exists on `paths` and `list` only; `list --json` prints the chat array. The JSON carries no version field
  yet, so do not rely on its shape across releases. `copy` prints text lines.
- Results are on stdout. Stderr holds the progress (steps, pages, counts, Telegram waits); it is not for parsing.
- The plan line: `plan: N messages (A albums, U units) (B bytes) by forward|copy; skipped: ...`. `by copy` means a
  protected source: each message is downloaded and re-sent.
- The result line: `finished|stopped|paused by Telegram for S s, run again later: done/total done (...)`. A pause is a
  `FLOOD_WAIT`: tell the user to run the same command later; the resume state makes it continue without duplicates.
- Errors print `error: <reason> (log folder: <path>)` and exit with status 1. Exit status 0 means success; clap usage
  errors exit with status 2.

## Typical session

1. `list` (with the user's build) and ask the user which ids are the source and the destination.
2. `copy --from <src> --to <dst> --kind <type> --dry-run --list`; show the plan line to the user.
3. On the user's go-ahead, the same command without `--dry-run` and `--list`, with `--report <file>.json`.
4. Run the same command again: it must plan 0 messages.

Deleting the moved source messages exists only in the desktop window, behind an explicit confirmation; an agent does
not do it.
