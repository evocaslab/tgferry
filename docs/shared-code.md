# Shared code first

Which local pieces have a twin in a shared library, and why the rest stay local. Shared sources:
[`@evocaslab/ui`](https://github.com/evocaslab/ui) (this app takes only its Vuetify-free `activity` entry) and the
Rust crate [`keel`](https://github.com/evocaslab/keel) (`evocaslab-keel` on crates.io). Surveyed against
`@evocaslab/ui` v0.82.0 and `keel` v0.6.1.

Already shared: the status bar, the activity log and its store (`UiStatusBar`, `UiActivityLog`, `createActivityLog`),
the About panel (`UiAboutPanel`), the page header (`UiPageHeader`), copying (`copyText`, `UiCopyButton`) and atomic
file writes (`keel::fs::atomic_write`, through `tgferry_core::files`).

Nothing is left to replace.

## Stays local

| Local piece | Reason |
| --- | --- |
| `features/CopyButton.vue` | a thin wrapper that gives `UiCopyButton` this app's texts |
| `redacted_debug!` in `dto.rs` | `keel::config::Secret` has no serde or TypeScript support, which these DTOs need |
| `SystemTime::now()` in `app.rs`, `activity.rs` and the CLI | plain timestamps; no test sets the time there |
| `copyDetails.ts` | hides phone numbers, api hashes and login codes, which the shared `redactSecrets` does not cover |
| `features/AboutScreen.vue` | shows `UiAboutPanel` and adds the app folders, licence, source and disclaimer |
| `features/ErrorBox.vue` | an inline error with focus control; the shared ones are a snackbar and a full page |
| focus ring rules in `style.css` | a few lines in the app's own colours |
| `i18n.ts` | the texts come from the backend tables with numbered placeholders |
| `pins.ts` | pins chat ids; the shared pins hold page locations |
| `markdown.ts`, `buildInfo.ts`, `guideLink.ts`, `AppIcon.vue`, `activityFeed.ts` | no twin (the last one feeds the shared log) |
| Transfer, login, guide and chat screens | domain screens; the shared fields and lists need Vuetify |
| `logging.rs` | daily files with a 7 day limit; `keel::telemetry` writes to the terminal or journal only |
| `paths.rs`, `session_store.rs`, `backoff.rs` and the other core modules | no twin |

Not used: `auth` (no web login), `anchor` (no database), `svgward` (no SVG from users).

## Upgrading the UI kit

The tag in `app/ui/package.json` is moved by hand; Dependabot ignores `@evocaslab/ui`.
