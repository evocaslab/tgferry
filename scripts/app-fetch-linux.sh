#!/usr/bin/env bash
# Fetch the Linux portable archive built by the GitHub Actions workflow `app`, verify its .sha256 and unpack it into
# dist/. No tag needed: by default the artifact of the latest successful push run on main (kept 14 days) is used.
#
# Usage: scripts/app-fetch-linux.sh [--tag vX.Y.Z] [--run RUN_ID]      (or `just app-fetch-linux`)
#   (no option)  latest successful run of the workflow `app` on main: workflow artifact tgferry-Linux-X64
#   --tag TAG    the archive attached to the GitHub release TAG (kept for good)
#   --run ID     a specific workflow run
# Needs: gh (logged in, read access to this repo), tar, sha256sum or shasum.
# Output: dist/tgferry-<version>-linux-x86_64/ (run ./tgferry inside it), and the archive next to it.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

tag=""
run=""
while [ $# -gt 0 ]; do
  case "$1" in
    --tag) tag="${2:?--tag needs a value}"; shift 2 ;;
    --run) run="${2:?--run needs a value}"; shift 2 ;;
    -h | --help) sed -n '2,9p' "$0"; exit 0 ;;
    *) echo "unknown argument: $1 (try --help)" >&2; exit 2 ;;
  esac
done

command -v gh >/dev/null 2>&1 || { echo "gh (GitHub CLI) is not installed or not logged in" >&2; exit 1; }

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

if [ -n "$tag" ]; then
  echo "downloading the Linux archive of release $tag"
  gh release download "$tag" --pattern 'tgferry-*-linux-*' --dir "$tmp"
else
  if [ -z "$run" ]; then
    run="$(gh run list --workflow app --branch main --event push --status success --limit 1 \
      --json databaseId --jq '.[0].databaseId // empty')"
    [ -n "$run" ] || { echo "no successful run of the workflow app on main (artifacts expire after 14 days)" >&2; exit 1; }
  fi
  echo "downloading the Linux artifact of workflow run $run"
  gh run download "$run" --name tgferry-Linux-X64 --dir "$tmp"
fi

shopt -s nullglob
archives=("$tmp"/tgferry-*-linux-*.tar.gz)
[ "${#archives[@]}" -eq 1 ] || { echo "expected one Linux archive, found ${#archives[@]}" >&2; exit 1; }
archive="${archives[0]}"
[ -f "$archive.sha256" ] || { echo "the checksum file $(basename "$archive").sha256 is missing" >&2; exit 1; }

(
  cd "$tmp"
  if command -v sha256sum >/dev/null 2>&1; then sha256sum -c "$(basename "$archive").sha256"; else shasum -a 256 -c "$(basename "$archive").sha256"; fi
)

mkdir -p dist
cp "$archive" "$archive.sha256" dist/
name="$(basename "$archive" .tar.gz)"
rm -rf "dist/$name"
tar -C dist -xzf "dist/$name.tar.gz"
echo "unpacked: dist/$name/tgferry"
