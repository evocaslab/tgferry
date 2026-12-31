#!/usr/bin/env bash
# Version bump and release notes for the app; the workflow `app` (job auto-release) runs it after a green push to main.
#
# Usage:
#   scripts/app-release.sh bump [--minor|--major] [--dry-run]
#       Raise the version (patch by default) in rust/Cargo.toml, rust/Cargo.lock (the workspace crates),
#       app/src-tauri/Cargo.toml and app/ui/package.json, and turn CHANGELOG.md's [Unreleased] section into
#       `## [X.Y.Z] - <UTC date>`. An empty [Unreleased] gets a "Changed" list of the commit subjects since the last
#       v* tag (merges and release commits left out). Prints the new version (only that with --dry-run, no file changes).
#   scripts/app-release.sh notes <X.Y.Z|vX.Y.Z>
#       Print that version's CHANGELOG.md section body (empty output when there is none).
#   scripts/app-release.sh changed <since> [ref]
#       Print `yes` when a new release is due (the shipped app changed between <since> and ref, default HEAD), else `no`.
#       What the archives are built from: rust, app, assets, the guides and the bundle script. Build settings never
#       count: rust/.cargo/config.toml, app/ui/pnpm-workspace.yaml. A change of only `devDependencies` in
#       app/ui/package.json does not count, nor does the pnpm-lock.yaml change that comes with it; a lock file change
#       on its own counts, and so does rust/Cargo.lock.
#
# No commit, no tag, no push: the caller does that (`just app-release-bump` locally, the workflow in CI).
# Linux + macOS (bash 3.2, POSIX awk).
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

usage() {
  sed -n '2,19p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
  exit "${1:-0}"
}

current_version() {
  sed -n 's/^version = "\(.*\)"/\1/p' rust/Cargo.toml | head -n1
}

# rewrite <file> <awk program> [awk -v args...]: run awk over the file and replace it only when awk succeeded.
rewrite() {
  local file="$1" prog="$2"
  shift 2
  local tmp
  tmp="$(mktemp "${file}.XXXXXX")"
  if awk "$@" "$prog" "$file" >"$tmp"; then
    mv "$tmp" "$file"
  else
    rm -f "$tmp"
    echo "failed to update $file" >&2
    exit 1
  fi
}

cmd_bump() {
  local part=patch dry=0
  while [ $# -gt 0 ]; do
    case "$1" in
      --minor) part=minor ;;
      --major) part=major ;;
      --dry-run) dry=1 ;;
      -h | --help) usage 0 ;;
      *) echo "unknown option: $1" >&2; usage 2 ;;
    esac
    shift
  done

  local old shell_old major minor patch new
  old="$(current_version)"
  shell_old="$(sed -n 's/^version = "\(.*\)"/\1/p' app/src-tauri/Cargo.toml | head -n1)"
  if [ "$old" != "$shell_old" ]; then
    echo "version mismatch: rust/Cargo.toml has $old, app/src-tauri/Cargo.toml has $shell_old" >&2
    exit 1
  fi
  if ! printf '%s\n' "$old" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+$'; then
    echo "not a plain X.Y.Z version: $old" >&2
    exit 1
  fi
  major="${old%%.*}"
  minor="${old#*.}"
  minor="${minor%%.*}"
  patch="${old##*.}"
  case "$part" in
    major) new="$((major + 1)).0.0" ;;
    minor) new="${major}.$((minor + 1)).0" ;;
    *) new="${major}.${minor}.$((patch + 1))" ;;
  esac
  if [ "$dry" -eq 1 ]; then
    echo "$new"
    return
  fi
  if git rev-parse -q --verify "refs/tags/v$new" >/dev/null; then
    echo "tag v$new exists already" >&2
    exit 1
  fi

  # First `version = ` line only: the [workspace.package] / [package] version, never a dependency.
  local first_version='!done && /^version = "/ { print "version = \"" v "\""; done = 1; next } { print }'
  rewrite rust/Cargo.toml "$first_version" -v v="$new"
  rewrite app/src-tauri/Cargo.toml "$first_version" -v v="$new"
  # The version the published CLI asks of the published core.
  rewrite rust/Cargo.toml \
    '/^tgferry-core = / { sub(/version = "[^"]*"/, "version = \"" v "\"") } { print }' -v v="$new"
  rewrite app/ui/package.json \
    '!done && /^  "version": "/ { print "  \"version\": \"" v "\","; done = 1; next } { print }' -v v="$new"
  # The workspace crates' entries in the lock file (the version line right after their name).
  rewrite rust/Cargo.lock \
    '/^name = "(evocaslab-)?tgferry-/ { ours = 1; print; next }
     ours && /^version = "/ { print "version = \"" v "\""; ours = 0; next }
     /^\[\[package\]\]/ { ours = 0 }
     { print }' -v v="$new"

  # CHANGELOG: the [Unreleased] body becomes the new section; an empty one gets the commit subjects.
  local body_file date last_tag
  body_file="$(mktemp)"
  awk '/^## \[Unreleased\]/ { in_u = 1; next } in_u && /^## \[/ { exit } in_u { print }' CHANGELOG.md >"$body_file"
  if ! grep -q '[^[:space:]]' "$body_file"; then
    last_tag="$(git describe --tags --abbrev=0 --match 'v[0-9]*' 2>/dev/null || true)"
    {
      echo
      echo "### Changed"
      echo
      if [ -n "$last_tag" ]; then
        git log --no-merges --format='- %s (%h)' "$last_tag..HEAD" | grep -v '^- Release [0-9]' || true
      else
        git log --no-merges --format='- %s (%h)' -n 30 HEAD | grep -v '^- Release [0-9]' || true
      fi
      echo
    } >"$body_file"
  fi
  date="$(date -u +%Y-%m-%d)"
  rewrite CHANGELOG.md \
    '/^## \[Unreleased\]/ {
       print; print ""; print "## [" v "] - " d
       while ((getline line < bf) > 0) print line
       skip = 1; next
     }
     skip && /^## \[/ { skip = 0 }
     !skip { print }' -v v="$new" -v d="$date" -v bf="$body_file"
  rm -f "$body_file"
  echo "$new"
}

cmd_notes() {
  [ $# -eq 1 ] || usage 2
  local v="${1#v}"
  awk -v h="## [$v]" 'index($0, h) == 1 { on = 1; next } on && /^## \[/ { exit } on { print }' CHANGELOG.md
}

runtime_package_json() {
  git show "$1:app/ui/package.json" |
    node -e 'const p = JSON.parse(require("fs").readFileSync(0, "utf8")); delete p.devDependencies;
      process.stdout.write(JSON.stringify(p))'
}

cmd_changed() {
  [ $# -ge 1 ] && [ $# -le 2 ] || usage 2
  local since="$1" ref="${2:-HEAD}" files other before after
  files="$(git diff --name-only "$since" "$ref" -- rust app assets docs/GUIDE.md docs/GUIDE.en.md \
    scripts/app-bundle.sh ':(exclude)rust/.cargo/config.toml' ':(exclude)app/ui/pnpm-workspace.yaml')"
  if [ -z "$files" ]; then
    echo no
    return
  fi
  other="$(printf '%s\n' "$files" | grep -Ev '^app/ui/(package\.json|pnpm-lock\.yaml)$' || true)"
  if [ -z "$other" ] && printf '%s\n' "$files" | grep -qx 'app/ui/package.json'; then
    before="$(runtime_package_json "$since")"
    after="$(runtime_package_json "$ref")"
    if [ "$before" = "$after" ]; then
      echo no
      return
    fi
  fi
  echo yes
}

[ $# -ge 1 ] || usage 2
sub="$1"
shift
case "$sub" in
  bump) cmd_bump "$@" ;;
  notes) cmd_notes "$@" ;;
  changed) cmd_changed "$@" ;;
  -h | --help) usage 0 ;;
  *) echo "unknown command: $sub" >&2; usage 2 ;;
esac
