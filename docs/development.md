# Develop tgferry

A plain cargo build has no Telegram client and runs on a pretend account (demo mode). The real client is behind the
cargo feature `mtproto`.

## Quick start from a clone

Nothing here touches Telegram. You need `just` and Rust; the window and the checks need more ([Needs](needs.md)).

```bash
just app-install             # UI packages, once (needs Node.js and pnpm)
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

## Builds and releases

Build the archives yourself: `just app-install && just app-bundle` (native, needs `cargo tauri` and, on Linux, the Tauri system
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
attestation. A minor or major release: run
`just app-release-bump --minor`, commit "Release X.Y.Z", tag `vX.Y.Z` and push both by hand. After an automatic
release, `main` on GitHub is one commit ahead: pull before the next change.

Remote download (Linux, no tag needed): every push to `main` keeps the Linux archive as a workflow artifact for 14 days
(`tgferry-Linux-X64`; the Windows one comes with a release). `just app-fetch-linux` (needs `gh` logged in) downloads the
Linux archive of the latest successful `main` run, checks the `.sha256` and unpacks it into `dist/`; `just app-fetch-linux
--tag vX.Y.Z` takes a release instead, `--run ID` a specific run.

## Secrets

Never commit a session file, `api_id`/`api_hash` or a login code: the `.gitignore` and a hook guard against it. The
DTOs that carry secrets have a redacted `Debug`, and the logs never print them.
