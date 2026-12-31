cargo_app := 'env PATH="$HOME/.cargo/bin:$PATH" cargo'
# Relative paths: recipes run in the justfile folder, and an absolute Windows path breaks under Git Bash.
app_ui := 'app/ui'
app_shell := 'app/src-tauri'

# Install the UI's packages from the lockfile.
[group('app')]
app-install:
    cd {{ app_ui }} && pnpm install --frozen-lockfile

# Regenerate the TypeScript types and command table from the Rust types (app/ui/src/api/generated).
[group('app')]
app-types:
    cd rust && UPDATE_BINDINGS=1 {{ cargo_app }} test -p tgferry-app bindings

# UI checks: vue-tsc, eslint, vitest (the generated types are checked by the Rust test `bindings_are_current`).
[group('app')]
app-check:
    cd {{ app_ui }} && pnpm check

# Browser checks on a mocked backend: axe, keyboard, 200 % text (first: playwright install chromium).
[group('app')]
app-e2e *args:
    cd {{ app_ui }} && pnpm exec playwright test {{ args }}

# Build the UI into app/ui/dist.
[group('app')]
app-build:
    cd {{ app_ui }} && pnpm build

# Open the desktop window on the demo account (Tauri shell, debug build; builds the UI first).
[group('app')]
app-window *args: app-build
    cd {{ app_shell }} && {{ cargo_app }} run -- --demo {{ args }}

# Portable archive for this OS in dist/ (zip on Windows, tar.gz elsewhere, with .sha256); needs cargo-tauri.
[group('app')]
app-bundle:
    scripts/app-bundle.sh

# A release bump by hand: the gate first, then `app-release-bump` (no commit, tag or push; CI does those).
[group('app')]
release *args: q-check
    scripts/app-release.sh bump {{ args }}

# Bump the version (patch; --minor, --major, --dry-run) and CHANGELOG; CI runs it after a green push to main.
[group('app')]
app-release-bump *args:
    scripts/app-release.sh bump {{ args }}

# Print one version's CHANGELOG section (the release notes), e.g. `just app-release-notes v0.2.0`.
[group('app')]
app-release-notes version:
    scripts/app-release.sh notes {{ version }}

# Download the Linux archive of the latest successful main build (or --tag vX), verify .sha256, unpack to dist/.
[group('app')]
app-fetch-linux *args:
    scripts/app-fetch-linux.sh {{ args }}

# Linux portable archive built from docker/Dockerfile.bundle (no sudo, only Docker; Tauri libraries inside the image).
[group('app')]
app-bundle-docker:
    scripts/app-bundle-docker.sh

# Smoke test of the Docker build: base and toolchain stages only, then the tool version check (no archive).
[group('app')]
app-bundle-docker-check:
    scripts/app-bundle-docker.sh --check

# Clippy and tests of the Tauri shell crate (its own workspace; needs the system libraries of Tauri).
[group('app')]
app-shell-check: app-build
    cd {{ app_shell }} && {{ cargo_app }} clippy --all-targets -- -D warnings && {{ cargo_app }} test
