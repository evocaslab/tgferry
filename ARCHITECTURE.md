# Architecture

Reviewed against the code on 2026-11-29. User stories: [docs/user-stories.md](docs/user-stories.md).

tgferry moves messages between two chats of one Telegram account, by content type. The account owner runs it on
their own computer, through a command line (`tgferry-cli`) or a desktop window (Tauri 2 + Vue 3). Everything else is a
local file: no server, no database, no account of ours.

## Context

```mermaid
flowchart LR
  owner([Account owner])
  tool[tgferry<br/>CLI or desktop window]
  tg[(Telegram<br/>MTProto data centers)]
  disk[(OS app folders<br/>config, data, logs, cache)]
  owner -- "api_id/api_hash, phone, code, 2FA (typed by the owner)" --> tool
  tool -- "list, read, forward or re-upload, delete (feature mtproto)" --> tg
  tool -- "credentials, session, resume state, reports, logs" --> disk
```

## Containers

```mermaid
flowchart TB
  subgraph ui["app/ui (Vue 3)"]
    screens["features/*.vue<br/>Login, Transfer, Activity"]
    transport["api/transport.ts<br/>+ api/generated (ts-rs)"]
    screens --> transport
  end
  shell["app/src-tauri<br/>one Tauri command: call(name, args)"]
  appcrate["tgferry-app<br/>COMMANDS table, App state, activity, texts"]
  cli["tgferry-cli<br/>binary tgferry-cli (clap)"]
  core["tgferry-core<br/>plan, dedupe, resume, backoff, transfer<br/>behind traits Account, Login, ResumeStore"]
  fake["core::fake<br/>in-memory account (demo, tests)"]
  mt["core::mtproto<br/>grammers client (feature mtproto)"]
  transport -- invoke --> shell --> appcrate --> core
  cli --> core
  core --> fake
  core -. "feature mtproto" .-> mt
```

## Codemap

- `rust/crates/tgferry-core`: all logic, plain Rust over the traits in `traits.rs` (`Account`), `login.rs` (`Login`)
  and `resume.rs` (`ResumeStore`). `plan.rs` builds the copy plan (filters, date and size limits), `dedupe.rs` and
  `present.rs` skip files already copied or already at the destination, `backoff.rs` obeys `FLOOD_WAIT`, `transfer.rs`
  runs the plan and saves progress, `cleanup.rs` deletes moved source messages (an optional, separate step),
  `report.rs` writes the JSON or CSV report. `fake.rs` is the in-memory account; `mtproto.rs` the real client.
- `rust/crates/tgferry-cli` (`src/main.rs`): the `tgferry-cli` binary with `paths`, `login`, `logout`, `list`, `copy`;
  `--demo` uses the fake account.
- `rust/crates/tgferry-app`: the API of the window, no UI and no Tauri. `commands.rs` holds the one `COMMANDS` table
  (name, argument type, result type, handler); `app.rs` the state behind it; `session.rs` the one session (fake or
  real); `texts.rs` the i18n texts from `assets/i18n/ua.txt` and `en.txt`; `bindings.rs` writes the TypeScript types.
- `app/src-tauri/src/main.rs`: the thin shell. One Tauri command, `call`, forwards to `commands::dispatch`;
  `--demo` or `TGFERRY_DEMO=1` selects the fake account.
- `app/ui`: the Vue 3 UI. `src/api/transport.ts` is the only file that reaches Tauri; `src/api/generated/` holds the
  generated DTO types and `commands.ts` (regenerate with `just app-types`, never by hand).

## The `mtproto` feature gate

The real Telegram client (`grammers`, `tokio`) is the cargo feature `mtproto` of `tgferry-core`
(`rust/crates/tgferry-core/Cargo.toml`), passed through by `tgferry-cli`, `tgferry-app` and `app/src-tauri`. It is
off by default: the gate and every test run without the network. Without it, `tgferry-cli list` or `copy` without `--demo`
stops with "the Telegram client is not built in" and the window has only the demo account.

## Where files go

`rust/crates/tgferry-core/src/paths.rs` decides every path (crate `directories`, the OS app folders; `tgferry-cli paths`
prints them). `TGFERRY_HOME` puts all four folders under one root (tests, portable runs).

| Folder | Holds |
| --- | --- |
| config | `config.yaml`, `credentials.yaml` (`api_id`, `api_hash`; owner-only mode) |
| data | `sessions/account.session` (owner-only), `transfers/<name>.json` (resume state), `reports/` (window reports) |
| logs | daily `tgferry.log.<date>`, last 7 kept, level from `TGFERRY_LOG` (`logging.rs`) |
| cache | rebuildable files |

On Unix the folders are made owner-only (`AppPaths::ensure`).

## Activity events

`tgferry-app/src/activity.rs` records every step the user waits on (connect, login steps, chat lists, previews, the
transfer with retries and failed items, deletions) as an `ActivityEvent`: a text key of `assets/i18n` with ids, counts
and seconds, never a secret or message text. The last events stay in memory; the UI polls the `activity` command and
shows the newest open one in the status bar and all of them in the activity panel. A new command adds its line in
`activity::for_command`.

## Release flow

`.github/workflows/app.yml` (workflow `app`): `gate` (the `just q-check` gate) on every change; `bundle-linux` on
pushes to `main`, `v*` tags and manual runs; `bundle-windows` on `v*` tags (its failure fails the run); `auto-release` after a green
push to `main` tags the manifests' version `vX.Y.Z` when it has no tag yet and starts the workflow on that tag (the
version and CHANGELOG are raised beforehand by a pull request, `just release`; nothing pushes to `main`); `release`
publishes the archives with their `.sha256` and a build provenance attestation. Archives are portable and unsigned
(`scripts/app-bundle.sh`).

## Invariants

- No network in tests: the logic runs against `core::fake`; the real client only behind `mtproto`.
- The UI, the shell and the command table cannot drift: the test `bindings_are_current` (`bindings.rs`) fails on stale
  generated types; eslint (`app/ui/eslint.config.js`) forbids `@tauri-apps/*` imports outside `src/api/transport.ts`.
- Secrets never leave the owner's machine or reach a log: DTOs holding them keep a redacted `Debug`; activity events
  and logs hold ids and counts only.
- The source chat is never changed by a copy; deleting moved messages is a separate, confirmed step that touches only
  messages the resume state marks as moved (`cleanup.rs`).
