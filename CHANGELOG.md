# Changelog

All notable changes to this project are recorded here. Format: [Keep a Changelog](https://keepachangelog.com/),
versioning: [SemVer](https://semver.org/).

## [Unreleased]

## [0.2.66] - 2027-01-01

### Fixed

- The deletion check of one transfer no longer stays on screen (with its old count) after another run or a reset.
- The app spaces its calls to Telegram also after it restores a waiting transfer at start.
- `tgferry-cli copy` takes a negative channel id after `--from` and `--to`.
- The status bar no longer shows "waiting" after a wait ends, is paused or is cancelled.
- An album with its caption on a later item is listed as captioned.
- The phone number is sent once, also on a double click; a "Stay logged in" choice that cannot be saved goes back.
- A message sent after a Telegram wait is recorded even when saving the state failed during the wait.
- Copying a text message without forwarding (a protected chat or "copy without label") no longer fails as expired.
- Turning "Stay logged in" off also deletes the session's side files at the next start.
- The guide says when "Continue by itself" can be unticked; the install command of the command line is given in full.
- The README says when the window offers "Save report": also after a Telegram wait it does not sit out, not while it is
  still waiting.
- Logging out in the app while offline or when Telegram returns an error now still clears the local login and deletes
  the session file (and its side files), while telling you that Telegram could not be reached so the session can be
  ended from another device.
- A message that failed on one run and moves on a later resumed run is no longer left listed as failed: the report lists
  it only as moved, and deletion can offer it. A message that fails on more than one run is listed once.
- With a date range set, a duplicate sent outside the range no longer hides a matching message or album inside the range
  (an album is still kept or dropped whole by its first message).
- In the command line, a paged copy (`--page-size` or `--search`) now writes the `--report` file when asked instead of
  silently skipping it, and `--dry-run --list` is refused up front with `--page-size` or `--search` instead of being
  silently ignored.
- The agent skill gives the right package name for building the command line with the real Telegram client.

## [0.2.65] - 2026-12-28

### Changed

- chore(deps): take @evocaslab/ui 0.83.1 (5f5ba06)

## [0.2.64] - 2026-12-28

### Fixed

- A message that arrived but whose answer was lost on the way (a dropped connection, a crash) is not sent a second time:
  every attempt and every resumed run uses the same send id, which Telegram does not deliver twice.
- An album that Telegram forwarded only in part is no longer counted as moved. It is listed as failed with the reason
  `partial`, is never offered for deletion and is not sent again by itself.

## [0.2.63] - 2026-12-27

### Fixed

- At 200 % text on a narrow phone, the transfer screen no longer scrolls sideways.

## [0.2.62] - 2026-12-27

### Changed

- refactor: write kept files through the shared atomic write (1d586f6)

## [0.2.61] - 2026-12-27

### Changed

- Shared UI kit 0.82.0 (was 0.79.0), with the kit's latest accessibility and layout fixes.
- Settings, keys, reports and transfer state are now saved by replacing the whole file, so a crash or a power cut cannot
  leave one half-written. A `config.yaml` that is a symbolic link is replaced by a regular file on the next save.

## [0.2.60] - 2026-12-25

### Changed

- Every screen starts with a clear heading and a line that says what it is for; the guide has a button that opens the
  login screen (shared UI kit 0.78.0 page layout).

## [0.2.59] - 2026-12-25

### Changed

- chore: shared UI kit 0.77.0 (e31d058)
- brand: name the kit profile (web) (1fba7dd)

## [0.2.58] - 2026-12-24

### Changed

- chore: the gate action takes pnpm from packageManager too (d20a890)
- docs: the dev-flow model says where the workflows take the pnpm version (e36fc3f)
- chore: pin pnpm by packageManager, not by the lock file (e6cd932)

## [0.2.57] - 2026-12-24

### Changed

- Shared UI kit 0.74.0: the About screen shows the build and date once, and a long value in the status bar wraps instead
  of being cut off

## [0.2.56] - 2026-12-24

### Changed

- docs: link the CHANGELOG from the README, so dossier check passes (37a3052)
- fix(ci): run the release test by a relative path, so the gate works on Windows (4637040)
- chore(deps-dev): bump the minor-and-patch group across 1 directory with 4 updates (486bf0e)
- ci: install-action 2.91.2, drop the Windows unzip shim (d022517)
- chore(deps): bump install-action to 2.91.2 and setup-uv to 10.4.2 (68c9c66)
- chore(deps): bump the minor-and-patch group across 1 directory with 3 updates (463a4a0)

## [0.2.55] - 2026-12-23

### Changed

- docs(dev-flow): the model names the autofix workflow (f981f49)
- ci: commit every possible auto-fix on pull requests (ac0fc3f)
- docs: README front door (maturity line and links for dossier front-door) (9e6b00f)
- ci: run cargo-deny in the nightly workflow (158537e)
- chore(deps): bump https://github.com/evocaslab/dossier (#41) (7952530)
- docs: dev-flow model names when a release is made (30e4e35)
- ci: auto-release skips build settings and dev dependencies (9ba6cbb)
- Dependabot: no cooldown for our own packages (da82766)
- Verify rustup-init and Node downloads by pinned sha256 in the bundle Dockerfile (5d5a90d)
- chore(deps): bump tokio in /rust in the minor-and-patch group (5fbda28)

## [0.2.54] - 2026-12-22

### Fixed

- A wait Telegram asks for at login, logout, the start of a transfer or the delete check now counts toward "waits in the last hour" and the account-at-risk warning

## [0.2.53] - 2026-12-22

### Added

- The chat pickers list the chats pinned in Telegram first and mark them; starred chats follow, an old one too, so
  both are picked with one click (B-261207-tgferry-pinned-chats).

## [0.2.52] - 2026-12-22

### Changed

- Bump serde-saphyr to 3.0 (lock 3.1.0) (b12b015)

## [0.2.51] - 2026-12-21

### Changed

- Paged run report: keep the end-of-run code under the function line limit (24134c1)
- A page-by-page run keeps a report that can be saved (6450748)

## [0.2.50] - 2026-12-21

### Changed

- The About tab uses the shared UI kit's About panel (logo, version and build, copy diagnostics) and an info icon;
  the kit is updated to 0.73.0 (B-261207-tgferry-shared-ui-about).

## [0.2.49] - 2026-12-20

### Changed

- brand: asset form brandforge 0.2.0 accepts, the logo master inside brand/ (B-261219-brand-kits-fix-schema, R-2612101811-e383) (5ed5ffa)

## [0.2.48] - 2026-12-19

### Changed

- The app counts the chats it lists for a search and the destination messages it reads for a preview or a run, and each
  of these reads can be stopped.
- A flood wait while checking what may be deleted shows the time left.
- Pause, Cancel and Ctrl+C now also cut short the wait before a retry after a temporary failure.

## [0.2.47] - 2026-12-18

### Changed

- chore(deps): 7 day release cooldown for pnpm and Cargo (343f9d1)

## [0.2.46] - 2026-12-18

### Changed

- chore(deps): minor and patch updates, npm dev tools and Cargo.lock (e877b94)
- docs: the dev-flow diagram names the user stories check at commit (f334ecd)
- chore: check user stories name existing tests (dossier 0.3.0 hook) (bbb155e)

## [0.2.45] - 2026-12-18

### Changed

- Pause and Cancel in the app, and the first Ctrl+C in the command line, now stop the download or upload of the file in
  progress; it is not counted as moved and is moved again on resume. A message Telegram is already sending is finished.
- The command line shows a count while it lists the chats and while it reads the destination's newest messages, and
  Ctrl+C stops both.

## [0.2.44] - 2026-12-18

### Fixed

- A page-by-page transfer in the app now shows how many messages it left out as repeated, expired or already in the
  destination, like a transfer planned at once.

## [0.2.43] - 2026-12-18

### Added

- The transfer form says whether a saved position exists for the chosen chats and selection, how many messages are
  already moved, and why "start from the oldest message" is disabled. Paired fields have equal widths.

## [0.2.42] - 2026-12-18

### Changed

- test(resume): pause then restart offers Resume; a newer state file is reported and kept (B-261207-tgferry-resume-after-restart) (1233d6f)

## [0.2.41] - 2026-12-18

### Changed

- Shared UI kit updated to v0.69.3.

## [0.2.40] - 2026-12-17

### Changed

- Make tgferry-core and tgferry-cli publishable on crates.io (2e7b451)
- chore: tierline 0.3.2 (dd59dc4)
- Move clippy and the UI check from commit to pre-push (T1) (75a9d7c)
- Rename bulwark to ommascan (recipe, env vars, suppressions, docs) (9be9bd1)

## [0.2.39] - 2026-12-16

### Added

- A large file shows how far its download and upload are, in the app and in the command line.

### Fixed

- In the command line, Ctrl+C now also stops the reading of a chat's history, `list --counts` and a paged
  `--dry-run`, not only a running copy.

## [0.2.38] - 2026-12-16

### Fixed

- Closing the app (or a crash) in the middle of a transfer, or after a Pause, now leaves a transfer you can Resume
  after the restart. The saved files carry a format version and are flushed to disk; an unreadable or newer saved
  transfer is reported and kept aside instead of being dropped.

## [0.2.37] - 2026-12-16

### Changed

- The shared UI kit is now v0.69.1; copy buttons use the shared one (same look and keys, the "Copied" status is read
  out by the shared live region).

## [0.2.36] - 2026-12-16

### Changed

- CLI: Ctrl+C now stops a copy gracefully, also in the middle of a Telegram wait: the first press finishes the current
  item and saves the state (a rerun goes on), the second quits at once.

## [0.2.35] - 2026-12-15

### Changed

- chore(deps): bump the minor-and-patch group across 1 directory with 7 updates (b6d01ae)

## [0.2.34] - 2026-12-14

### Added

- The app says "Waiting for another operation to finish..." when a call is queued behind one that holds the
  connection to Telegram.
- A page-by-page transfer says which part of the source chat it is reading.

### Fixed

- Releases carry the Windows archive again (0.2.29 to 0.2.33 were published with the Linux one only).
- A wait Telegram asks for during the chat search, the chat overview card, "Show list" or the start of "Count all"
  is now counted down, can be cancelled and is followed by the answer, instead of an error.

## [0.2.33] - 2026-12-14

### Fixed

- When Telegram asks to wait during a preview or "Count all", the app now shows a countdown and goes on by itself
  instead of failing with an error. Both waits can be cancelled.

## [0.2.32] - 2026-12-13

### Changed

- deps: serde_json 1.0.157 (RUSTSEC-2026-0649, -0650) (7c11095)

## [0.2.31] - 2026-12-13

### Added

- The command line says what it is doing, on stderr: each step of `copy`, each page of a paged copy and its dry run,
  each chat of `list --counts`, growing counts while reading and moving, and a retry after a temporary failure.
  Stdout is unchanged. A pipe or a file gets plain lines, at most one count every 5 seconds.

### Changed

- `list --counts` and `copy` without `--page-size` read histories page by page: a failed or flood-limited page is
  retried alone, and `list` now waits a Telegram wait out instead of stopping with an error.

## [0.2.30] - 2026-12-13

### Added

- The command line counts a Telegram wait down and continues by itself (waits up to 24 h), where it stopped before at
  a wait over 15 minutes.
- The app, the command line and the log say how long Telegram asked to wait and how many times in the last hour. At 3
  waits within an hour, or one over 15 minutes, a warning says the account is at risk. Nothing stops because of it.

## [0.2.29] - 2026-12-13

### Changed

- The transfer screen and report show each reason a message was left out, with its own count.
### Fixed

- A text search also finds plain text messages, not only media captions.

## [0.2.28] - 2026-12-10

### Added

- A system notification when a waiting transfer continues by itself and when a transfer finishes.
- The app and the command line space out history reads (1 s) and forwards or sends (3 s), and slow down further
  after Telegram asks to wait.

## [0.2.27] - 2026-12-10

### Fixed

- A flood wait while a resumed transfer looks the chats up is counted down again instead of stopping with an error.

## [0.2.26] - 2026-12-10

### Changed

- backlog: recheck TypeScript 7 support (2c7f50a)
- feat(transfer): page number, smaller page after a flood wait, 200k bounded-memory test (e9f508f)

## [0.2.25] - 2026-12-10

### Added

- A running transfer shows done and total for each content type and says when it is still reading.
- A page-by-page transfer shows which part it is on and about how many there are.
- After Telegram asks to wait, a page-by-page transfer takes a smaller next part.
- The source and destination of the last transfer are selected again while they are among your recent chats.

### Changed

- Speed and time left follow the last minute, not the whole run; a page-by-page run shows no time left.

## [0.2.24] - 2026-12-09

### Changed

- chore: repin @evocaslab/ui to v0.66.1 (36447d7)
- docs: dev-flow rule in AGENTS.md (3ce09b7)

## [0.2.23] - 2026-12-07

### Changed

- feat(delete): the delete check and run show how far they are and can be stopped (b259168)

## [0.2.22] - 2026-12-07

### Fixed

- Checking and deleting the moved messages show how many messages are read and deleted, and have a Stop button.

### Fixed

- Starting a transfer of a long chat shows how many messages have been read, instead of "0 of 0", and Pause and
  Cancel work while it reads.
## [0.2.21] - 2026-12-07

### Added

- When Telegram asks to wait, the app shows a countdown with the time it ends and continues by itself then (never
  earlier). Pause and Cancel work during the wait, a new checkbox turns the automatic continuing off, and a waiting
  transfer is still there after the app is closed and opened again (it must be open to continue).
## [0.2.20] - 2026-12-07

### Fixed

- A wait Telegram asked for while the app was still reading the chats no longer stops the transfer as an error.
- With big text on a narrow window, a chat with a very long title can again be brought fully on screen: the chat list
  scrolls with the page there instead of in its own box.

## [0.2.19] - 2026-12-07

### Changed

- chore(deps): patched cross-spawn 7.1.2 and minimatch 11.0.10 in the UI lock file (5d465f4)

## [0.2.18] - 2026-12-07

### Fixed

- Step 3 shows the content types again: with nothing ticked the preview failed with "no content type is selected", so
  the checkboxes never appeared.
- The guide renders bold, italic and links, and the bullets inside a numbered step no longer restart the numbering.
- Empty date fields look empty (the Linux window drew today's date in them, though no limit was set).
- A copy of a big chat waits out Telegram's flood wait while reading a page, instead of ending with an error.

### Changed

- Every content type is ticked by default; your own choice is still remembered.
- A value in the guide has a small copy icon instead of a "Copy" button that broke the line.
- The date and limit fields sit side by side.
- A page-by-page copy of a big chat asks Telegram for one page at a time (by type, date and text) instead of reading the
  whole chat for every page. A text search on a real account goes by words, so a fragment from the middle of a word may
  be left out. Not yet checked on a real big chat.

## [0.2.17] - 2026-12-07

### Changed

- docs: opt in to the dev-flow conformance check (ddcf398)
- wip: test assert message carries no chat field (CodeQL rust/cleartext-logging #2) (24b5d8c)
- docs: dev flow (kind, tiers, release, changelog rule) and Atlas model docs/architecture/dev-flow (b9b3e36)

## [0.2.16] - 2026-12-06

### Added

- Big chats in the window: the Transfer screen has "Page size", "Search text" and "Start from the oldest message"
  (the same paged copy and resume cursor as the CLI flags; the message and size limits are off while they are set);
  the guide (en and ua) and README name them (B-261205-tgferry-big-data-search-and-chunks, slice 2).

## [0.2.15] - 2026-12-06

### Changed

- chore(deps): bump taiki-e/install-action (#4) (a9b671a)
- chore(deps): bump the minor-and-patch group in /app/ui with 4 updates (#5) (3c7e4a4)
- chore(deps): bump taiki-e/install-action to 2.90.8 (pin) (bf71d93)

## [0.2.14] - 2026-12-05

### Added

- Big chats in the CLI: `copy --page-size N` and `copy --search TEXT` read the source one page of matches at a time
  (kind, date range and caption text), copy page by page with one page in memory, and keep a cursor in the state file,
  so a stopped run resumes where it stopped and copies nothing twice (`--restart` ignores the cursor; `--dry-run` counts
  by pages). The app screen and the real-Telegram server search are still to do
  (B-261205-tgferry-big-data-search-and-chunks, slice 1).

## [0.2.13] - 2026-12-03

### Added

- Pinned chats: a star on each row of the chat picker pins the chat to the top of the list (both pickers share the
  pins, kept in this browser profile) (B-261202-long-chats-type-filter-progress-pins, step 7 in part).

## [0.2.12] - 2026-12-02

### Changed

- The About tab shows the licence, the source address (with a copy button) and the "not affiliated with Telegram"
  line, and has a "Copy details for a bug report" button (version and build only, no folders)
  (B-261202-long-chats-type-filter-progress-pins, step 8 in part, R-2612030112-021f).

## [0.2.11] - 2026-12-02

### Changed

- feat: Account::messages_of reads only the ticked kinds (B-261202-long-chats-type-filter-progress-pins, R-2612021820-4911) (e64eecd)

## [0.2.10] - 2026-12-02

### Changed

- The Transfer screen starts with no content type ticked (Start stays off until one is), has "Select all" and "Clear
  all", and remembers the last ticked types (B-261202-long-chats-type-filter-progress-pins, step 1 in part).

## [0.2.9] - 2026-12-01

### Changed

- "Count all" counts the whole chat in the background: the screen shows how many messages were read so far (of
  about how many, from Telegram's counter) and a button to stop; a stopped count keeps what it read, and the next
  "Count all" continues from there. New commands `count_start`, `count_status`, `count_cancel`; the preview's `full`
  field is gone.
- A chat's history read once (by a preview, the list or a count) is kept while the app runs, so the next preview or
  list of that chat reads nothing; it is read again after a transfer or delete from it, a logout or another login.
  The list (`plan_list`) reads within the same few seconds as the preview and says when it covers only the newest
  part (`complete`).

## [0.2.8] - 2026-12-01

### Added

- A chat picked as the source shows at once what it holds: its message count per content type and its 5 newest
  messages (date, sender, type, one line of text or the file name), from Telegram's counters and one short page,
  whatever the chat's size; nothing is downloaded. New command `chat_overview`.

### Changed

- The preview of a long chat reads its history for 3 seconds at most and then says the counts are "at least" this
  much, from the newest part; a "Count all" button reads the whole chat. The transfer itself still reads everything.
## [0.2.7] - 2026-11-30

### Changed

- Test: assert message names the chat id, not its title (CodeQL rust/cleartext-logging #1) (3023c85)

## [0.2.6] - 2026-11-29

### Added

- Activity panel: a transfer that switches from forwarding to copying because the chat forbids forwarding says so
  once; a panic shows as an internal error ("see the log file", where it happened, never its message); the session
  lines (saved after login or removed at the next start, removed on logout, removed at start when "stay logged in"
  is off) and what the "stay logged in" choice means when the settings are saved. New activity kind `app`.
- Windows build: the exe's version info names the publisher and the copyright (`bundle.publisher`,
  `bundle.copyright`); the README says how to check a release's provenance and that an antivirus may flag the new
  unsigned exe.

## [0.2.5] - 2026-11-29

### Changed

- Renamed to **tgferry** (formerly `tg-media-move`): crates `tgferry-core`, `tgferry-cli`, `tgferry-app`; the window's
  binary `tgferry`, the command line `tgferry-cli`; archives `tgferry-<version>-<os>-<arch>`; environment variables
  `TGFERRY_HOME`, `TGFERRY_DEMO`, `TGFERRY_LOG`; app id `dev.evocaslab.tgferry`. The app moves the folders of the old
  name to the new ones once, so a saved session and the transfer state survive. New mark (a ferry carrying a message),
  brand kit (`brand/brand.yaml`, `docs/brand.md`) and the decision record `docs/decisions/D-261129-name-tgferry.md`.
- Dependabot: TypeScript majors are ignored until vue-tsc supports them.

## [0.2.4] - 2026-11-29

### Changed

- chore: public-ready: hosted runners, cache and gh-cli hardening, license, saphyr, scan fixes (68215a1)
- Add ARCHITECTURE.md, user stories and the agent skill for public readiness (2270720)

## [0.2.3] - 2026-11-29

### Changed

- chore(deps): vue 3.5.46, TypeScript 6.0 (supersedes Dependabot #7) (f15665e)

## [0.2.2] - 2026-11-29

### Added

- Status bar and activity panel: the window always shows the link to Telegram (connecting, connected, waiting on a
  Telegram limit with the time, failed), the account and the step that runs now; every step, wait, retry and error is
  listed in the activity panel in plain language with the technical text under "Details" and Copy log; a new error is
  announced at once and stays on the bar until dismissed. Uses `@evocaslab/ui/activity` (R-2611291501-efba).

## [0.2.1] - 2026-11-29

### Added

- Automatic releases: a green push to `main` that changed the app bumps the patch version and this CHANGELOG, tags
  `vX.Y.Z` and publishes the release with each archive's `.sha256`, notes from this file, and a build provenance
  attestation once the repository is public (`scripts/app-release.sh`, `just app-release-bump`, workflow `app`;
  B-261129-tgmm-auto-release, R-2611291205-1609).

### Changed

- Dependencies: clap 4.6.10, `taiki-e/install-action` 2.90.5 (pinned SHA), UI dev tools @playwright/test 1.65.1,
  vitest 5.1, eslint 10, jsdom 31, @types/node 26; TypeScript stays on 5.9 until vue-tsc and typescript-eslint support
  7 (B-261129-ui-typescript-7, R-2611291351-3504).
- CI runs on the HQ self-hosted runner (repository variable `RUNNER`, `ubuntu-latest` when unset): the gate, the Linux
  archive, the automatic release and the release job; GitHub-hosted runners only for the Windows archive (`v*` tags
  or a manual run with `windows: true`, best effort: a release without it still publishes the Linux archive) and the
  Docker smoke check (manual run with `docker: true`); a release run is never cancelled by a newer push
  (B-261125-tg-media-move-ci-branch, R-2611291446-97aa).

## [0.2.0] - 2026-11-22

### Changed

- About: copy buttons for the version line and the config, data, logs and cache folders
  (B-261121-tg-media-move-copy-ui-logo-versioning).
- Guide: fenced code blocks render as one command with a copy button, and `<placeholder>` parts in a code value or
  block are outlined; copying one says to replace them first (B-261121-tg-media-move-copy-from-guide).
- Accessibility: `eslint-plugin-vuejs-accessibility` in the UI lint, the progress bar has a name, and a Playwright run
  (`just app-e2e`, axe plus the keyboard path plus 200 % text, 390 and 1280 px, both themes) found and fixed text that
  ignored the browser's text size (a px body font), sideways scrolling and squeezed checkboxes at large text, a sticky
  bar that covered the window (it scrolls away when it takes over 40 %), and a too small scroll margin under the bar
  (R-2611220437-ba60, B-261121-tg-media-move-a11y-lint-e2e, B-261121-tg-media-move-font-scale).
- The guide has a "Copy" button after every value in code (the Telegram app form fields: title, short name, platform,
  description), with "Copied" shown and announced (R-2611220228-6aad).
- The version footer sits at the bottom of the window on a short screen and follows the content on a long one
  (R-2611220223-b16e).
- The progress line counts items, not messages, and says an album counts as one
  (B-261121-tg-media-move-albums-and-improvements, R-2611211521-dce3).
- The "real client not checked on a real account" banner is removed: the first real run worked
  (B-261118-tg-media-move-real-client-and-pickers, R-2611211521-dce3).

### Added

- The window gets the rest of the albums item: "Max messages" and "Max size (MB)" fields next to the dates on the
  Transfer screen (they reach the preview and Start like the dates; the preview shows what the limits left out), a
  "Show list" view of the plan (one line per unit, new command `plan_list` reusing `report::list_lines`) and a "Save
  report" button after a run ends (new command `report_save` writing the core `Report` as JSON or CSV by file name,
  atomically, into the `reports` folder of the data folder; a file-name field because the app has no file chooser)
  (B-261121-tg-media-move-albums-and-improvements, R-2611220437-ba60).
- A file that is already in the destination chat is skipped, so a re-run after an interrupt does not duplicate it: a
  media message among the destination's newest 2000 counts as present when it has the same file unique id, or the same
  size and file name (a copy re-uploads the file and gets a new id); an album counts only when every member is there.
  New client call `Account::recent_messages` (fake and `mtproto.rs` implementations), the pure `plan::build_skipping`,
  `Message::file_name`; the skipped count shows in the CLI plan line ("at the destination"), the report
  (`skipped.at_destination`) and the app preview (`at_destination`, and an optional `to` in the preview request). Not
  yet checked on a real account (B-261121-tg-media-move-albums-and-improvements, R-2611220437-ba60).
- `tg-media copy --dry-run --list` (one line per plan unit: first id, kind, bytes, album members and caption flag) and
  `--report FILE.json|.csv` (moved with album grouping, skipped counts, failed with reason, destination, times; written
  atomically; no captions or names), from the new core module `report.rs`
  (B-261121-tg-media-move-albums-and-improvements, R-2611211521-dce3).
- An optional date range and limits for a transfer: `tg-media copy --since YYYY-MM-DD --until YYYY-MM-DD
  --max-messages N --max-bytes N` (UTC, `--until` includes its whole day; a backwards range is refused), the same
  optional fields in the app's preview and start requests, and from/to date fields on the Transfer screen whose
  preview counts only the period (B-261119-tg-media-move-date-range).
- A placeholder logo: the master `assets/logo.svg` (two chat bubbles and an arrow, to be replaced when the name and
  mark are final), the app icon set in `app/src-tauri/icons` (made from it with `images-render` and `cargo tauri
  icon`; the Windows and Linux builds and the window use it) and the mark in the app header
  (B-261121-tg-media-move-copy-ui-logo-versioning, R-2611211525-8137).
- Copy buttons (one shared `CopyButton`: clipboard with a fallback, "Copied" for 1.5 s, announced to screen readers):
  the chat id and the `t.me` link of a picked chat, the transfer report, and "Copy details" on every error. The error
  details hold the error code and message, the version and the commit, and are scrubbed of phone numbers, api hashes
  and named secrets; fields other than code and message are never read (tests prove it)
  (B-261121-tg-media-move-copy-ui-logo-versioning, R-2611211525-8137).
- One version everywhere: the workspace version plus the git commit and the build date, shown as
  `0.1.0 (commit, build date)` in the About screen, in a footer under every screen and by `tg-media --version`. The
  stamp is made by `tg-media-core/build.rs` (`TG_MEDIA_COMMIT` and `TG_MEDIA_BUILD_DATE` override it; the Docker build
  passes them as build args because its context has no `.git`; "unknown" when nothing is known)
  (B-261121-tg-media-move-copy-ui-logo-versioning, R-2611211525-8137).
- Albums move as albums: messages that share a Telegram `grouped_id` are one unit (planned, counted in progress and
  resumed as one, forwarded in one call or re-sent as one album in the original order with the caption on the same
  item; a failed item fails and retries the whole album; a date, count or size limit cuts between albums). The preview
  shows the number of albums next to the files. The real-Telegram album send (`mtproto` feature) is written from the
  crate docs but not yet tried on a real account (R-2611211521-dce3).

### Changed

- Start, Save (login keys) and Check (deletion) show a spinner while their call runs and ignore a second click or
  Enter until the answer is in (R-2611211214-d459).
- `just app-bundle-docker` builds the Linux archive from `docker/Dockerfile.bundle` (digest-pinned Ubuntu base, a
  toolchain stage, BuildKit cache mounts for cargo and pnpm) instead of one `docker run` script, so a source-only
  rebuild reuses the toolchain layers; `just app-bundle-docker-check` and a CI job smoke-test the toolchain stage
  (R-2611211425-1908).
- A search result outside your chats (a stranger, a public channel you never joined) is marked "not in your chats"
  and cannot be picked as a source or a destination; a person or bot named by `@username` or a `t.me` link can,
  contact or not. Start checks both chats again as they are now (R-2611211206-da56).
- Search pickers instead of loading every chat: the Transfer screen is three steps (source chat, destination chat,
  what to move with a dry-run preview). A picker shows the recent chats on open (one dialogs page, cached) and searches
  Telegram as you type (debounced 400 ms, at least 2 characters, each query cached for 2 minutes; an id, `@username`
  or `t.me` link is resolved once). The Chats tab and the `chats` and `resolve_chat` commands are replaced by
  `chat_search`; a FloodWait is its own error code (`flood_wait`).
- The title, language and tabs stay fixed at the top while a screen scrolls.
- Icons, focus and keyboard: a small inline icon set (tabs, picker rows by chat kind, a magnifier in the search field,
  the transfer buttons, errors), the caret starts in the source search and moves to the destination search and then
  to step 3 as the user picks; arrow keys, Home and End walk the results and the tabs, Esc clears a search, `/` jumps
  to the search; a failed action moves focus to its error; a skip link, tab panels, `role="status"` and `aria-busy`
  on progress and loading; password fields get a Show/Hide button; full-width result rows, 32-44 px targets,
  checkboxes on one line with their text, no layout shift while the result heading changes, and reduced motion
  respected. The error box's Copy button is translated.
- The Guide (Ukrainian and English) explains the two logins (the app's `api_id` and `api_hash` from my.telegram.org,
  then the account login) with a worked example of the Telegram form and copy-paste values; install and build details
  stay in the README. The Login screen links to the matching Guide section (why two logins, the keys, the code step).
- Dependencies: the pinned GitHub Actions are updated (checkout v7.0.1, setup-node v7.1.0, upload-artifact v7.0.2,
  download-artifact v8.0.2, pnpm/action-setup v6.1.1); `glob` and `minimatch` are overridden to patched versions in the
  UI's dev dependencies (two moderate advisories).
- The portable archives are built with the real Telegram client (`--features mtproto`), so the downloaded Linux and
  Windows builds can log in to a real account; `--demo` still starts the fake account.
- One logged-in account instead of an old and a new one: a transfer moves messages from a source chat to a destination
  chat of the same account (one `Account` trait, one login, `--from` and `--to` in the CLI).

### Added

- The desktop window runs on the real client when built with the `mtproto` feature (demo stays the default): one
  session kept behind a lazy factory, "stay logged in" setting, logout that deletes the session, chat pickers with
  search and lookup by `@username`, `t.me` link or id, a count-free chat list for real accounts, progress with bytes,
  speed and time left, and an optional deletion of successfully moved messages (separate step, count-confirmed, off by
  default). `just app-fetch-linux` downloads the portable Linux build of main from CI and checks its `.sha256`.

- The real Telegram client (feature `mtproto`, `grammers` 0.12, off by default, never run against Telegram yet): login
  (phone, code, 2FA password), dialogs, history by type, server-side forward in batches, download and re-send as the
  fallback, `FLOOD_WAIT` and forward-restricted mapped to the transfer errors. CLI `login`, `logout` and
  `list --counts`. The session file is created with mode 0600 in a private folder and removed with its SQLite side
  files on logout; the api keys are saved private and never printed. New `TransferError::Unsupported` (a message that
  cannot be copied is reported, not retried).

- Content types (text, photo, video, document, voice or video note, audio, sticker or GIF, link, poll or location,
  other): the chat list and the preview show count and size per type, the user ticks the types to move (default all),
  and the transfer moves only those in the original order. Forward is the default; a chat that forbids forwarding is
  copied without the label, and the preview states the mode. Source messages are never deleted. No date range yet.

- Scaffold: Rust workspace (`tg-media-core`, `tg-media-cli`, `tg-media-app`), Tauri 2 + Vue 3 app with Ukrainian
  (default) and English texts, the Guide, and a demo mode on a fake account.
- Portable Linux (`.tar.gz`) and Windows (`.zip`) bundles with `.sha256` files, built by `scripts/app-bundle.sh`
  and the `app` workflow.
