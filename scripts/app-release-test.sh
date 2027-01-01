#!/usr/bin/env bash
# Tests of `app-release.sh changed` and `decide` on a throwaway repository: what changes the app, and when a tag is due.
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

# `decide`: origin/main is the ref the workflow fetches before it asks.
mkdir -p app/src-tauri
echo 'version = "1.2.3"' >rust/Cargo.toml
echo 'version = "1.2.3"' >app/src-tauri/Cargo.toml
git add -A
git commit -qm "version 1.2.3"
# A merge commit, as a landed pull request leaves on main.
git checkout -qb side
echo side >side.txt
git add -A
git commit -qm side
git checkout -q -
git merge -q --no-ff -m "Merge pull request #1" side
head="$(git rev-parse HEAD)"
git update-ref refs/remotes/origin/main "$head"

# decide_is <stdout> <stderr substring> <name>
decide_is() {
  local got said
  got="$(scripts/app-release.sh decide "$head" 2>err)"
  said="$(cat err)"
  if [ "$got" != "$1" ] || [[ "$said" != *"$2"* ]]; then
    echo "FAIL $3: want '$1' / '$2', got '$got' / '$said'" >&2
    failed=1
  fi
}

decide_is v1.2.3 "" "an untagged version on a merge commit"

git tag v1.2.3 HEAD~1
decide_is "" "v1.2.3 is tagged already (no app change since then)" "a tagged version"

git tag -f v1.2.3 "$(git rev-list --max-parents=0 HEAD)" >/dev/null
mkdir -p app/ui/src
echo x >app/ui/src/main.ts
git add -A
git commit -qm "app change"
head="$(git rev-parse HEAD)"
git update-ref refs/remotes/origin/main "$head"
decide_is "" "the app changed since v1.2.3" "a tagged version with app changes"

git tag -d v1.2.3 >/dev/null
git update-ref refs/remotes/origin/main HEAD~1
decide_is "" "main moved past $head" "main moved"

[ "$failed" -eq 0 ] && echo "app-release: 7 changed and 4 decide cases pass"
exit "$failed"
