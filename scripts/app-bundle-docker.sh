#!/usr/bin/env bash
# Build the Linux portable archive in a container, for machines without sudo (no Tauri system libraries on the host).
# Only Docker with BuildKit is required; the build is docker/Dockerfile.bundle.
#
# Usage: scripts/app-bundle-docker.sh            (or `just app-bundle-docker`)
#        scripts/app-bundle-docker.sh --check    (or `just app-bundle-docker-check`): build up to the toolchain stage
#                                                and run its version check, no archive
# Output: dist/tgferry-<version>-linux-<arch>.tar.gz (+ .sha256), owned by you.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"
export DOCKER_BUILDKIT=1

if [ "${1:-}" = "--check" ]; then
  docker build --file docker/Dockerfile.bundle --target toolchain --tag tgferry-toolchain:check .
  echo "toolchain stage ok"
  exit 0
fi

mkdir -p dist
# --output replaces dist/ content with the archive files only, so keep older archives: export to a scratch folder first.
out="$(mktemp -d "$root/dist/.out.XXXXXX")"
trap 'rm -rf "$out"' EXIT
# The image has no .git: stamp the commit (with "-dirty" for uncommitted changes) and the UTC date as build args.
commit="$(git rev-parse --short HEAD 2>/dev/null || echo unknown)"
if [ -n "$(git status --porcelain 2>/dev/null)" ]; then commit="${commit}-dirty"; fi
docker build --file docker/Dockerfile.bundle --target out --output "type=local,dest=$out" \
  --build-arg "TGFERRY_COMMIT=$commit" --build-arg "TGFERRY_BUILD_DATE=$(date -u +%Y-%m-%d)" .
mv "$out"/tgferry-* dist/
ls -1 dist/tgferry-*
