# tgferry

tgferry moves messages between two chats of one Telegram account, by content type, for a person who runs it on their
own account.

Status: experimental (0.x releases; see [Current state](#current-state)).

- **What.** A Rust core with a CLI and a desktop window (Tauri 2 + Vue 3), in Ukrainian (default) and English, with a
  dry-run preview, dedupe, backoff, pause and resume.
- **Why.** Sorting media between chats by hand is slow; tgferry picks messages by type and resumes from a state file
  after a stop.
- **How.** Download the archive for your system ([Portable download](#portable-download)), check its `.sha256`,
  unpack and run.

A project of `evocaslab`, formerly named `tg-media-move`.

tgferry is an independent tool that uses the Telegram API with your own `api_id`; it is not made, endorsed or
supported by Telegram. Brand: [docs/brand.md](docs/brand.md).

## Current state

A working skeleton. The window, the CLI, the transfer logic (dedupe, backoff, pause and resume, resume from a
state file) and the tests run on a **fake account** (demo mode). The real Telegram (MTProto, `grammers`) client is written
behind the cargo feature `mtproto` (off by default in a plain cargo build; the release archives are built with it);
the steps for a first run on your own account are in [First real run](#first-real-run-the-account-owner-command-line-linux-or-windows).
The window uses it when built with `--features mtproto`
(login screen with "stay logged in" and log out, a three-step Transfer screen: the source chat, then the destination,
each picked from the recent chats or by a server search (title, `@username`, `t.me` link or id; debounced, at least 2
characters, cached, so the app never lists every dialog), then what to move with a dry-run preview, progress with speed and time left, and an optional delete of the moved messages with an explicit
confirmation that carries the count, off by default); the maintainer's first real-account run worked (R-2611211521-dce3), so the "not checked" banner is gone. Backlog: HQ `B-261118-telegram-media-transfer-rust`.

Guides for the person who runs it: [docs/GUIDE.md](docs/GUIDE.md) (Ukrainian), [docs/GUIDE.en.md](docs/GUIDE.en.md).
What changed in each release: [CHANGELOG.md](CHANGELOG.md).
Why the name and the design choices: [decision records](docs/decisions/). Reporting a vulnerability and what the app
keeps on your computer: [SECURITY.md](SECURITY.md).

## Portable download

No installer: download the archive for your system, check the `.sha256`, unpack, run.

- Windows: `tgferry-<version>-windows-x86_64.zip`, run `tgferry.exe`. Needs the Microsoft WebView2 runtime
  (part of Windows 11 and of current Windows 10 updates; otherwise install the "Evergreen Bootstrapper" from Microsoft).
- Linux: `tgferry-<version>-linux-x86_64.tar.gz`, run `./tgferry`. Needs WebKitGTK 4.1
  (`libwebkit2gtk-4.1-0`, in current Ubuntu and Debian).
- The builds are **unsigned**: Windows SmartScreen shows "Windows protected your PC" on the first start; choose
  "More info", then "Run anyway". Check the `.sha256` first, and on a public release the build provenance:
  `gh attestation verify <archive> --repo evocaslab/tgferry`. A new unsigned exe can also be flagged by an antivirus
  (ESET did, 2026-11-29) until it has a reputation; the Linux archive is the alternative meanwhile.

Build them yourself: `just app-install && just app-bundle` (native, needs `cargo tauri` and, on Linux, the Tauri system
libraries) or `just app-bundle-docker` (Linux archive built from `docker/Dockerfile.bundle`, no sudo, only Docker with BuildKit; layers and cargo caches are reused, so a source-only rebuild is fast). The result is in
`dist/`. The GitHub Actions workflow `app` runs the gate on every change and builds the Linux archive on pushes to
`main`, on GitHub-hosted runners (a private copy uses the self-hosted runner named by the repository variable `RUNNER`
when it is set); a `v*` tag
also builds Windows (GitHub-hosted; a failure fails the run, the Linux archive is still released) and attaches the archives to the release (a manual run builds Windows
with `windows: true`). It needs no secret beyond the default `GITHUB_TOKEN`.

Releases are automatic: after a green push to `main` that changed the app (`rust/`, `app/`, `assets/`, the guides or
the bundle script) since the last `v*` tag, the job `auto-release` bumps the patch version and the CHANGELOG
(`just app-release-bump`), pushes the commit "Release X.Y.Z" and the tag `vX.Y.Z`, and starts the workflow on that
tag, which publishes the release: each archive with its `.sha256`, notes from the CHANGELOG, and a build provenance
attestation (`gh attestation verify <archive> --repo evocaslab/tgferry`) once the repository is public
(GitHub offers attestations on private repositories only with Enterprise Cloud). A minor or major release: run
`just app-release-bump --minor`, commit "Release X.Y.Z", tag `vX.Y.Z` and push both by hand. After an automatic
release, `main` on GitHub is one commit ahead: pull before the next change.

Remote download (Linux, no tag needed): every push to `main` keeps the Linux archive as a workflow artifact for 14 days
(`tgferry-Linux-X64`; the Windows one comes with a release). `just app-fetch-linux` (needs `gh` logged in) downloads the
Linux archive of the latest successful `main` run, checks the `.sha256` and unpacks it into `dist/`; `just app-fetch-linux
--tag vX.Y.Z` takes a release instead, `--run ID` a specific run.

## Quick start

```bash
just q-check                 # the whole gate (fmt, clippy, tests, UI checks)
just rust-cli list --demo    # the CLI on the fake account
just rust-cli copy --demo --from 1 --to 5 --kind photo --dry-run
just rust-cli copy --demo --from 1 --to 5 --page-size 500 --search holiday   # a big chat: pages, a search, a cursor
just app-window              # the desktop window in demo mode (needs the Tauri system libraries)
just app-e2e                 # browser checks of the UI on a mocked backend: axe, keyboard, 200 % text (not in q-check;
                             # first: cd app/ui && pnpm exec playwright install chromium; APP_E2E_WEBKIT=1 adds WebKit)
```

## Layout

- `rust/crates/tgferry-core`: the transfer logic behind traits (`Account`, `Login`, `ResumeStore`), fakes, no network
  in tests. `mtproto` (feature) is the real Telegram client; `telegram_map` (error and content-kind mapping) and
  `session_store` (private session file) are plain code with tests.
- `rust/crates/tgferry-cli`: the `tgferry-cli` binary (`paths`, `login`, `logout`, `list`, `copy`).
- `rust/crates/tgferry-app`: the command table the window uses (one table, generated TypeScript types in
  `app/ui/src/api/generated`, regenerate with `just app-types`) and the i18n texts (`assets/i18n/*.txt`).
- `app/src-tauri`: the thin Tauri 2 shell (its own cargo workspace; one `call` command). `app/ui`: the Vue 3 UI.
- Config, data (sessions, transfer state) and logs live in the OS app folders, never in the repo (`tgferry-cli paths`).

## First real run (the account owner, command line, Linux or Windows)

For a first run, use your own account and two throwaway chats (for example two new private channels or
"Saved Messages" and a new group), and read each result before the next step.

1. Get the keys: <https://my.telegram.org>, API development tools, create an application, copy `api_id` and `api_hash`.
2. Log in (builds the real client; the first build downloads and compiles `grammers`, a few minutes):

   ```bash
   cd rust
   cargo run -p evocaslab-tgferry-cli --features mtproto -- login
   ```

   It asks for `api_id`, `api_hash` (hidden, saved once in `credentials.yaml`, mode 0600, never printed), your phone,
   the code from your Telegram app, and the two-step password if you have one. The session is saved in the data folder
   (`tgferry-cli paths`), `sessions/account.session`, mode 0600 in a 0700 folder.
3. List: `cargo run -p evocaslab-tgferry-cli --features mtproto -- list` (chats, kind, "protected" flag), then
   `... list --counts` for counts per type (reads every history: slow on a big account).
4. Plan only: `... copy --from <id> --to <id> --kind photo --dry-run`.
5. Copy a small batch: the same without `--dry-run`. Check in Telegram that the messages arrived in order, with
   captions, and that the source is untouched. Run it again: it must plan 0 messages (resume and dedupe).
6. A chat with "restrict saving content" must fall back to download and re-send on its own.
7. Done: `... logout` ends the session on Telegram and deletes the local session file. If it says Telegram did not
   confirm, end the device in Telegram, Settings, Devices. Deleting `data/sessions/account.session*` by hand also works;
   delete `credentials.yaml` in the config folder to forget the keys.

Known limits: a file is held in memory while it is copied; a GIF or sticker re-sent as a copy arrives as a plain file;
polls, locations and contacts cannot be re-sent as copies (reported as failed, not retried); secret chats are never
listed. After a `FLOOD_WAIT` the run counts the wait down and continues by itself. Ctrl+C stops the command line
cleanly (see "Stopping" below).

## For developers: keys, limits, command line

The guides ([docs/GUIDE.md](docs/GUIDE.md), [docs/GUIDE.en.md](docs/GUIDE.en.md)) are written for non-engineers; the
technical details live here.

- **api_id and api_hash.** Telegram needs a key pair for any program that logs in. Open <https://my.telegram.org>, log in
  with the account's phone, choose API development tools, create an application, copy `api_id` (a number) and
  `api_hash` (a string), and paste them on the Login screen (Save keys). They stay on this computer; treat `api_hash`
  like a password.
- **Before a real transfer (the account owner, on their own device):** end other sessions (Settings > Devices),
  set a new long two-step password, consent to the copy, and log in personally; nobody else handles the phone, code or
  password.
- **Command line:** `tgferry-cli list`, then `tgferry-cli copy --from <chat> --to <chat> --kind photo --dry-run`, then the
  same without `--dry-run`. Without `--kind` every type moves; `--copy-without-label` sends copies.
  `--dry-run --list` adds one line per unit of the plan (first message id, kind, bytes; an album shows "album of N",
  its ids and whether it has a caption). `--report FILE.json|.csv` writes, after a real run, the moved ids (albums
  grouped), skipped counts, failed ids with the reason, the destination chat id and the times; any other extension is
  refused before the run. The report never holds captions, names, phone numbers or secrets.
- **Progress:** `copy` and `list` say on stderr what they are doing (each step, each page, each counted chat, counts of
  messages read and units moved, Telegram waits and retries); stdout holds only the result. In a pipe or a file the
  counts are plain lines, at most one every 5 seconds.
- **Stopping:** the first Ctrl+C drops the download or upload in progress, saves the state and ends the run; a
  message Telegram is already sending or forwarding is finished first. A second Ctrl+C quits at once: the state is saved
  every 25 moved units (a paged copy: a quarter of the page size, at least 25), before a Telegram wait and after each
  page, so up to that many of the last moves may then be missing from it. Run the same command again: a file already at
  the destination is skipped, and any other message goes out under the id it had, which Telegram does not deliver twice
  (how long it remembers an id is not documented).
- **An album that arrived only in part** is listed as failed with the reason `partial`: it is not counted as moved, never
  deleted from the source and not sent again by itself. Look at the destination and send what is missing by hand.
- **The same in the window:** step 3 of the Transfer screen has the dates and the "Max messages" and "Max size (MB)"
  fields (applied when you leave a field; the preview shows how many units the limits left out), the "Big chat" fields
  "Page size" and "Search text" plus "Start from the oldest message" (the `--page-size`, `--search` and `--restart`
  flags; not together with the two limits), "Show list" under the
  preview (the `--list` lines, the first 1000 units) and, after a run ends (finished, paused or waiting), "Save report":
  a file name ending in `.json` or `.csv` (default `tgferry-report-<date>.json`), written atomically into the
  `reports` folder of the app's data folder, with its full path shown. The window has no file chooser yet (no Tauri
  dialog plugin), hence the name field.
- **Limits:** protected chats refuse forwarding, so each message is downloaded and re-sent as a copy (slower, uses
  traffic); secret chats are device-bound and cannot be moved; expired media is skipped and counted as failed;
  `FLOOD_WAIT` (Telegram rate limit) is waited out (up to 24 h; the window can be told not to, with "Continue by
  itself"); duplicates
  (same Telegram unique id) are copied once.
- **Pacing:** with the real client the app and the command line leave 1 s between history pages and 3 s between
  forwards or sends (`tgferry-core/src/pace.rs`). A `FLOOD_WAIT` doubles that interval (at most 60 s); every 20
  successes in a row take a fifth off, never below the start. Telegram publishes no limits for user accounts, so these
  numbers are a judgement, not a promise. The demo account is not paced.
- **Wait warnings:** every wait is shown and logged with its length and the number of waits in the last hour. At 3 in
  an hour, or one over 15 minutes, the window and the command line warn that the account is at risk. Nothing stops by
  itself. Both limits are a judgement, not Telegram's numbers. The recent waits are kept in `waits.json` in the data
  folder, so the next run still counts them.
- **Notifications:** the window shows a system notification when a waiting transfer continues by itself and when a
  transfer finishes.
- **Files already at the destination:** before a run the tool reads the newest 2000 messages of the destination chat
  (a bounded window, so a big chat costs at most 20 requests) and skips a source file that is already there: the same
  file unique id, or the same size and file name (a copy re-uploads a file, which gives it a new id). An album is
  skipped only when every member is there; a partly present album is sent whole. A file older than the window is not
  found and is sent again. The count shows in the plan line ("at the destination"), the report and the app preview.
- **Troubleshooting:** `PHONE_CODE_INVALID` (wrong or expired code), `PASSWORD_HASH_INVALID` (wrong 2FA password),
  `FLOOD_WAIT_X` (wait X seconds); the state file in the data folder keeps progress; logs never hold codes or
  passwords.

## Use with AI agents

An AI agent that runs the tool for a user reads [skills/tgferry/SKILL.md](skills/tgferry/SKILL.md): the
`tgferry-cli` commands, the demo account, dry runs first, and the rule that the agent never handles the user's `api_id`,
`api_hash`, login code, two-step password or session. An agent that changes the code reads [AGENTS.md](AGENTS.md) (the
binding rules) and [ARCHITECTURE.md](ARCHITECTURE.md) (the structure); [docs/user-stories.md](docs/user-stories.md)
says what the tool is for; [docs/shared-code.md](docs/shared-code.md) says what comes from shared libraries.

## Safety

Never commit a session file, `api_id`/`api_hash` or a login code: the `.gitignore` and a hook guard against it. The
DTOs that carry secrets have a redacted `Debug`, and the logs never print them.

## License

Either of the Apache License 2.0 (`LICENSE-APACHE`) or the MIT license (`LICENSE-MIT`), at your option (`LICENSE`).
The name and the logo are not licensed.

## Needs

<!-- needs:begin (generated by scripts/needs.py render; do not edit) -->
| Need | Contexts | Level | Why |
| --- | --- | --- | --- |
| `git` (tool) | develop, ci | required | version control and worktrees |
| `just` (tool) | develop, test, ci, release | required | every command is a recipe |
| `cargo` (tool) | develop, test, ci, release | required | builds and tests the Rust workspace |
| `prek` (tool) | develop, ci | required | runs the hooks of q-hooks |
| `uv` (tool) | develop, ci | required | runs the needs app |
| `pnpm` (tool) | develop, test, ci, release (app) | required | installs and checks the app's UI (q-check runs app-check) |
| `build-essential,pkg-config,libwebkit2gtk-4.1-dev,libgtk-3-dev,libayatana-appindicator3-dev,librsvg2-dev,libssl-dev,libxdo-dev,libdbus-1-dev,patchelf,xdg-utils` (package) | ci, release (app-shell) [linux] | optional | only the Tauri shell links WebKitGTK; the core, the CLI and the UI checks do not |
| `cargo-nextest` (tool) | develop, test | optional | faster test runner |
| `cargo-deny` (tool) | develop, ci (supply-chain) | optional | advisories, licenses and bans for the Rust dependencies |
| `crates.io,static.crates.io,github.com,registry.npmjs.org` (network) | develop, ci, release | required | the first build fetches crates and packages; later builds work offline |
| `telegram.org` (network) | run (telegram) | required | the real transfer talks MTProto to Telegram's data centers (the demo mode needs none) |
| `playwright-chromium` (data) | test, ci (app-e2e) | optional | the browser of just app-e2e; q-check needs none |
<!-- needs:end -->
