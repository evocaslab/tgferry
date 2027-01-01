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
  (`github:evocaslab/ui#<ref>`), as the other evocaslab apps take it. Use only its Vuetify-free parts here:
  the `@evocaslab/ui/activity` entry (status bar, activity log, toasts, copy), `@evocaslab/ui/pages` (screen
  heading and main action) and `testing/plain-elements` in the browser tests.
- Activity: every backend step the user waits on (connect, login, fetch, transfer, retry, error) is recorded as an
  `ActivityEvent` (`activity.rs`; text keys in `assets/i18n`, ids and counts only, never secrets or message text) and
  shown by the status bar and the activity panel. A new command adds its line in `activity::for_command`.
- Builds are portable archives for Linux and Windows (`scripts/app-bundle.sh`, workflow `app`); unsigned.
- `needs.yaml` lists what the repo needs by context; `needs` is an installed app (`evocaslab-needs`, pinned where the hooks call it), the
  table in `docs/needs.md` is generated (`needs render`).
- Name and mark: `tgferry`, lower-case, from `brand/brand.yaml` and `docs/brand.md`; never "Telegram" as the app's
  name, never the Telegram logo or paper plane (it is a third-party tool, not affiliated with Telegram).
- Recipes follow HQ `practices/just-task-runner.md`: `<prefix>-<action>`, a `[group]` and a one-line comment each.

## Dev flow

Repo kind: **bot with data, desktop app** (a Telegram account's session lives on the user's machine; builds are portable
archives, no server, no deploy). Flow: [HQ dev-flow](https://github.com/evocaslab/hq/blob/main/practices/dev-flow.md),
tiers: [gate-tiers](https://github.com/evocaslab/hq/blob/main/practices/gate-tiers.md); the model is
`docs/architecture/dev-flow` (Atlas; `atlas check docs/architecture/dev-flow --repo-root .`).

Conformance: dev-flow, zones-tiers

Zones and the periodic tier are in `dev-flow.toml`, in shadow mode: nothing is skipped. A new hook input outside its
zone's `needs` goes into `needs` in the same commit.

| Tier | Where | What runs |
| --- | --- | --- |
| T0 commit | `prek` hooks (`.pre-commit-config.yaml`) | whitespace, YAML/TOML, secrets, `needs-current`, `cargo fmt` |
| T1 push | `just q-check` | fmt, clippy `-D warnings`, Rust tests, generated types, UI checks (vue-tsc, eslint, vitest) |
| T2 landing | `hq repos-ship` (local gate) and the `gate` job of `.github/workflows/app.yml` on a pull request | `just q-check` |
| T3 main | `app.yml` on push to main | `gate`, `bundle-linux` (Linux archive), then `auto-release` |
| T4 nightly | `.github/workflows/nightly.yml`, 01:17 UTC and on request (`gh workflow run nightly.yml`) | `just app-e2e` (Playwright axe, keyboard, 200 % text), and in a second job `just rust-deny` (cargo-deny); blocks no merge or release; run `app-e2e` by hand too after a UI change |

- Environments: none (no server, no stage; a rule-4 criterion would need a real Telegram account, which the maintainer
  tests by hand on the `mtproto` feature). Promotion is a tag, and a release goes through a pull request: on a branch
  `just release` (the gate, then `scripts/app-release.sh bump`), commit `Release X.Y.Z`, land it. The job `auto-release`
  (green push to main) tags a version that has no `vX.Y.Z` yet and starts the tag run; it never pushes to main. The job
  `release` publishes the Linux and Windows archives with a `.sha256` each. The smoke is the archive build (`bundle-linux`, `just app-bundle-docker`); there is no
  separate smoke recipe. Rollback: the previous tag's archive.
  The shared release kit (`rust-cli-release` of `evocaslab/.github`) is not used: the archives are desktop app bundles
  that `app.yml` builds, not one plain CLI binary.
- Changelog: every user-visible change adds its entry under `## [Unreleased]` in `CHANGELOG.md` in the same commit
  (`app-release.sh` turns it into the release section; an empty section falls back to the commit subjects). Internal-only
  changes are not listed.
- A refusal at commit or landing is fixed at its cause on the branch, then run again. Never `--no-verify` or `SKIP=`,
  never a hand-written push to main; a weakened gate needs a `Gate-change:` line.
- WIP is committed and pushed to the work branch too. An unlanded or WIP branch merges `origin/main` first, then
  continues, and lands only by the dev flow.

## Tasks live in HQ

This repo keeps no `docs/backlog/B-*.md` files: its tasks live in HQ's backlog (`backlog_repo.source = hub`,
exported at `5533b1a82b2b0be38d0e9434f8764ed051e65a8e`). Pick, claim, note, file and close them with the `hq` MCP (`backlog_next`,
`backlog_file`, `backlog_done`) or `hq backlog`; the `no-backlog-files` hook refuses an item file. The old
text of an item: `git show 5533b1a82b2b0be38d0e9434f8764ed051e65a8e:docs/backlog/<id>.md`. Practice:
[tasks-in-hq](https://github.com/evocaslab/hq/blob/main/practices/tasks-in-hq.md).
