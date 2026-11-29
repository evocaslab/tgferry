#!/usr/bin/env bash
# Check the layer rules of AGENTS.md and ARCHITECTURE.md (text matching, no build, no network).
#
# Usage: scripts/boundaries.sh
#
#   core     rust/crates/tgferry-core depends on no other crate of the repo and not on Tauri
#   app      rust/crates/tgferry-app does not depend on Tauri or the CLI (it is the API of the window, no UI)
#   ui-api   no `@tauri-apps` import and no `fetch(` in app/ui/src outside app/ui/src/api
#
# One line per problem, then exit 1; prints "ok: ..." and exits 0 when clean. Run by `dossier check` (boundaries).
set -euo pipefail

cd "$(dirname "$0")/.."
problems=0

problem() {
  echo "$1"
  problems=$((problems + 1))
}

if grep -nE '^(tgferry-(app|cli)|tauri)' rust/crates/tgferry-core/Cargo.toml; then
  problem "core: tgferry-core depends on another crate of the repo or on Tauri"
fi
if grep -nE '^(tgferry-cli|tauri)' rust/crates/tgferry-app/Cargo.toml; then
  problem "app: tgferry-app depends on the CLI or on Tauri"
fi
while IFS= read -r hit; do
  problem "ui-api: ${hit} (only app/ui/src/api talks to the backend)"
done < <(grep -rnE "@tauri-apps|\bfetch\(" app/ui/src --include='*.ts' --include='*.vue' | grep -v '^app/ui/src/api/' || true)

if [ "${problems}" -gt 0 ]; then
  exit 1
fi
echo "ok: core, app and ui-api boundaries hold"
