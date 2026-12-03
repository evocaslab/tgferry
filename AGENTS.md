# tgferry: instructions for AI agents

Moves messages between two chats of one Telegram account, by content type. Read [README.md](README.md) first (status, layout, commands).
Best practices live in HQ `practices/` (index: `~/dev/hq/practices/README.md`); this file keeps only the binding rules.

## Rules

- The gate is `just q-check` (fmt, clippy `-D warnings`, tests, generated types, UI checks); it must pass before a
  commit. `just q-hooks` runs the prek hooks.
- Strict lints, no escape hatches: fix the code; a lint is silenced only by `#[expect(..., reason = "...")]`.
- All logic sits in `tgferry-core` behind traits; tests use the fakes and never touch the network. Real Telegram code
  stays behind the `mtproto` feature until it is tested on a real account (ask the maintainer).
- One command table (`tgferry-app/src/commands.rs`) serves the window; the TypeScript types are generated
  (`just app-types`, test `bindings_are_current`); never edit `app/ui/src/api/generated` by hand.
- UI: texts come from the backend (`assets/i18n/ua.txt`, `en.txt`; Ukrainian default; the test fails on a missing key).
  No `@tauri-apps` import or `fetch` outside `app/ui/src/api`. Every screen shows loading, empty and error states.
- UI accessibility: `eslint-plugin-vuejs-accessibility` (recommended rules) runs in `just app-check`; a rule is silenced
  only with a reason comment. `just app-e2e` (Playwright on the mocked backend, not in `q-check`: it needs a browser
  from `pnpm exec playwright install chromium`) runs axe, the keyboard path and 200 % text on every screen at 390 and
  1280 px in both themes; run it after a UI change. Screenshots land in `app/ui/e2e-shots/` (gitignored).
- Secrets: never commit sessions, `api_id`/`api_hash`, login codes or 2FA passwords; never log them; DTOs holding them
  keep the redacted `Debug`. Config, data and logs go to the OS app folders (`paths.rs`).
- Dependencies come from crates.io and npm only; no private packages, no secrets in CI beyond `GITHUB_TOKEN`. One
  exception: the shared UI kit `@evocaslab/ui` (a public GitHub repo), pinned to a tag or a full commit sha
  (`github:evocaslab/ui#<ref>`), as the other evocaslab apps take it. Use only its Vuetify-free `@evocaslab/ui/activity`
  entry here (status bar, activity log, toasts, copy).
- Activity: every backend step the user waits on (connect, login, fetch, transfer, retry, error) is recorded as an
  `ActivityEvent` (`activity.rs`; text keys in `assets/i18n`, ids and counts only, never secrets or message text) and
  shown by the status bar and the activity panel. A new command adds its line in `activity::for_command`.
- Builds are portable archives for Linux and Windows (`scripts/app-bundle.sh`, workflow `app`); unsigned.
- `needs.yaml` lists what the repo needs by context; `scripts/needs.py` is vendored from HQ (`just practices-sync`), the
  README "Needs" table is generated (`scripts/needs.py render`).
- Name and mark: `tgferry`, lower-case, from `brand/brand.yaml` and `docs/brand.md`; never "Telegram" as the app's
  name, never the Telegram logo or paper plane (it is a third-party tool, not affiliated with Telegram).
- Recipes follow HQ `practices/just-task-runner.md`: `<prefix>-<action>`, a `[group]` and a one-line comment each.

## Tasks live in HQ

This repo keeps no `docs/backlog/B-*.md` files: its tasks live in HQ's backlog (`backlog_repo.source = hub`,
exported at `49cf1846179a7f73705555440dd06ececff1dc97`). Pick, claim, note, file and close them with the `hq` MCP (`backlog_next`,
`backlog_file`, `backlog_done`) or `hq backlog`; the `no-backlog-files` hook refuses an item file. The old
text of an item: `git show 49cf1846179a7f73705555440dd06ececff1dc97:docs/backlog/<id>.md`. Practice:
[tasks-in-hq](https://github.com/evocaslab/hq/blob/main/practices/tasks-in-hq.md).
