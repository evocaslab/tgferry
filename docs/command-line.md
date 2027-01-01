# The command line and its details

For engineers; the step-by-step guide for everyone is [GUIDE.en.md](GUIDE.en.md) (Ukrainian: [GUIDE.md](GUIDE.md)).
The release archives hold the window only: install `tgferry-cli` with
`cargo install evocaslab-tgferry-cli --features mtproto --locked` or build it from a clone.

## First real run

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
cleanly (see "Stopping" in [Details](#details)).

## Details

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
  its ids and whether it has a caption); it is refused with `--page-size` or `--search` (a paged dry run counts matches
  page by page without holding a whole-chat list). `--report FILE.json|.csv` writes, after any real run, the moved ids
  (albums grouped in a normal run; one entry per moved message in a paged run with `--page-size` or `--search`, which
  also lists what earlier runs with the same state file moved from this source), skipped counts, failed ids with the
  reason, the destination chat id and the times; any other extension is refused before the run. The report never holds
  captions, names, phone numbers or secrets.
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
  preview (the `--list` lines, the first 1000 units) and, after a run ends (finished, paused, or stopped by a Telegram wait it does not sit out), "Save report":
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
