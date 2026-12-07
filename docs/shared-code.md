# Shared code first

Which local pieces have a twin in a shared library, and why the rest stay local. Shared sources:
[`@evocaslab/ui`](https://github.com/evocaslab/ui) (this app takes only its Vuetify-free `activity` entry) and the
Rust crate [`keel`](https://github.com/evocaslab/keel). Surveyed against `@evocaslab/ui` v0.65.0 and `keel` v0.5.1.

Already shared: the status bar, the activity log and its store (`UiStatusBar`, `UiActivityLog`, `createActivityLog`).

## To replace

| Local piece | Size, used by | Shared twin | What is missing first |
| --- | --- | --- | --- |
| `app/ui/src/clipboard.ts` | 35 lines; `CopyButton`, `GuideScreen` | `copyText` | the shared fallback does not give focus back to the control |
| `app/ui/src/features/CopyButton.vue` | 51 lines; About, chat picker, transfer, error box | `UiCopyButton` | a visible label, a value built on click, a visible failure text |
| temp file and rename in `resume.rs`, `report.rs`; plain write in `config.rs` | 3 places | `keel::fs::atomic_write` | the dependency rule (below) |
| `redacted_debug!` in `dto.rs` | 3 types | `keel::config::Secret` | the dependency rule (below) |
| `SystemTime::now()` in `app.rs`, `activity.rs`, CLI `main.rs` | 3 places | `keel::clock::Clock` | the dependency rule (below) |

The dependency rule: [AGENTS.md](../AGENTS.md) allows crates from crates.io only. `keel` is delivered by git tag, and
a crate with a git dependency cannot be published to crates.io. The `keel` rows wait for a `keel` release there or for
a change of that rule.

## Stays local

| Local piece | Reason |
| --- | --- |
| `copyDetails.ts` | hides phone numbers, api hashes and login codes, which the shared `redactSecrets` does not cover |
| `features/AboutScreen.vue` | lists the app folders; `UiAboutPanel` is not in the Vuetify-free entry |
| `features/ErrorBox.vue` | an inline error with focus control; the shared ones are a snackbar and a full page |
| focus ring rules in `style.css` | a few lines in the app's own colours |
| `i18n.ts` | the texts come from the backend tables with numbered placeholders |
| `pins.ts` | pins chat ids; the shared pins hold page locations |
| `markdown.ts`, `buildInfo.ts`, `guideLink.ts`, `AppIcon.vue`, `activityFeed.ts` | no twin (the last one feeds the shared log) |
| Transfer, login, guide and chat screens | domain screens; the shared fields and lists need Vuetify |
| `logging.rs` | daily files with a 7 day limit; `keel::telemetry` writes to the terminal or journal only |
| `paths.rs`, `session_store.rs`, `backoff.rs` and the other core modules | no twin |
| `scripts/needs.py` | a vendored copy, kept in step by `just practices-sync` |

Not used: `auth` (no web login), `anchor` (no database), `svgward` (no SVG from users).

## Upgrading the UI kit

The tag in `app/ui/package.json` is moved by hand; Dependabot ignores `@evocaslab/ui`.
