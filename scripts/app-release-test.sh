#!/usr/bin/env bash
# Tests of `app-release.sh changed` on a throwaway repository: which commits make a release.
#
# Usage: scripts/app-release-test.sh
set -euo pipefail

src="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)/app-release.sh"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
# A commit hook exports GIT_DIR and friends; they would point the throwaway repository at this one.
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_COMMON_DIR GIT_OBJECT_DIRECTORY
cd "$tmp"
git init -q
git config user.email test@example.com
git config user.name test
git config core.hooksPath /dev/null

mkdir -p scripts rust/.cargo app/ui/src
cp "$src" scripts/app-release.sh

# package <dependency version> <devDependency version>
package() {
  printf '{"name": "ui", "dependencies": {"vue": "%s"}, "devDependencies": {"vite": "%s"}}\n' "$1" "$2" \
    >app/ui/package.json
}

package 1 1
echo lock >app/ui/pnpm-lock.yaml
echo lock >rust/Cargo.lock
git add -A
git commit -qm base

failed=0
# expect <yes|no> <name>: commit the edits made so far, compare with the commit before, then drop them.
expect() {
  local got
  git add -A
  git commit -qm "$2"
  got="$(scripts/app-release.sh changed HEAD~1)"
  if [ "$got" != "$1" ]; then
    echo "FAIL $2: want $1, got $got" >&2
    failed=1
  fi
  git reset -q --hard HEAD~1
}

echo x >rust/.cargo/config.toml
echo x >app/ui/pnpm-workspace.yaml
expect no "build settings only"

package 1 2
echo new >app/ui/pnpm-lock.yaml
expect no "devDependencies with their lock file"

package 2 1
echo new >app/ui/pnpm-lock.yaml
expect yes "a dependency"

echo new >app/ui/pnpm-lock.yaml
expect yes "pnpm lock file alone"

echo new >rust/Cargo.lock
expect yes "Cargo lock file"

package 1 2
echo x >app/ui/src/main.ts
expect yes "devDependencies with app code"

echo x >README.md
expect no "a file the archives do not hold"

[ "$failed" -eq 0 ] && echo "app-release changed: 7 cases pass"
exit "$failed"
