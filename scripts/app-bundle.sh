#!/usr/bin/env bash
# Build the desktop app (Tauri 2) as a PORTABLE archive: the bare binary (it embeds the UI) plus README and guides.
# No installer, nothing to install: unpack and run.
#
# Usage: scripts/app-bundle.sh            (or `just app-bundle`)
#
# Needs: cargo-tauri (`cargo install tauri-cli --version '^2' --locked`), pnpm with the UI packages installed
# (`just app-install`), and on Linux the Tauri system libraries (WebKitGTK 4.1; or `just app-bundle-docker`).
# Native build only: every OS builds its own archive (CI has one runner per OS).
#
# Output, with <os> = linux | windows | macos and <arch> = x86_64 | aarch64:
#   dist/tgferry-<version>-<os>-<arch>.tar.gz   Linux, macOS
#   dist/tgferry-<version>-<os>-<arch>.zip      Windows (tgferry.exe inside)
#   each with a .sha256 file next to it.
# <version> is `version` in rust/Cargo.toml; app/src-tauri/Cargo.toml must match.
# Unsigned: Windows SmartScreen warns on the first start (README "Portable download"). Windows needs the WebView2
# runtime (part of Windows 11 and of current Windows 10 updates).
# Linux + macOS (bash 3.2); on Windows run it from Git Bash.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
export PATH="$HOME/.cargo/bin:$PATH"
cd "$root"

if ! cargo tauri --version >/dev/null 2>&1; then
  echo "cargo-tauri is missing: cargo install tauri-cli --version '^2' --locked" >&2
  exit 1
fi

version="$(sed -n 's/^version = "\(.*\)"/\1/p' rust/Cargo.toml | head -n1)"
shell_version="$(sed -n 's/^version = "\(.*\)"/\1/p' app/src-tauri/Cargo.toml | head -n1)"
if [ "$version" != "$shell_version" ]; then
  echo "version mismatch: rust/Cargo.toml has $version, app/src-tauri/Cargo.toml has $shell_version" >&2
  exit 1
fi

case "$(uname -s)" in
  Linux) os=linux; exe="" ;;
  Darwin) os=macos; exe="" ;;
  MINGW* | MSYS* | CYGWIN*) os=windows; exe=".exe" ;;
  *) echo "unsupported OS: $(uname -s)" >&2; exit 1 ;;
esac
arch="$(uname -m)"
case "$arch" in
  arm64 | aarch64) arch=aarch64 ;;
  x86_64 | amd64 | AMD64) arch=x86_64 ;;
esac
name="tgferry-${version}-${os}-${arch}"

# --no-bundle: only the release binary, no installer. The UI is built first by beforeBuildCommand.
# --features mtproto: the real Telegram client is in the archive (the maintainer asked for a build that logs in to a real
# account); `--demo` still starts the fake account.
(cd app/src-tauri && cargo tauri build --no-bundle -- --features mtproto)

target="${CARGO_TARGET_DIR:-$root/app/src-tauri/target}"
mkdir -p dist

sha() {
  if command -v sha256sum >/dev/null 2>&1; then sha256sum "$1"; else shasum -a 256 "$1"; fi
}

stage="dist/$name"
rm -rf "$stage"
mkdir -p "$stage"
cp "$target/release/tgferry$exe" "$stage/"
cp README.md docs/GUIDE.md docs/GUIDE.en.md "$stage/"
case "$os" in
  windows)
    rm -f "dist/$name.zip"
    if command -v zip >/dev/null 2>&1; then (cd dist && zip -qr "$name.zip" "$name"); else (cd dist && 7z a -tzip -bso0 "$name.zip" "$name"); fi
    archive="$name.zip"
    ;;
  *)
    tar -C dist -czf "dist/$name.tar.gz" "$name"
    archive="$name.tar.gz"
    ;;
esac
rm -rf "$stage"
(cd dist && sha "$archive" >"$archive.sha256")
echo "dist/$archive ($(du -h "dist/$archive" | cut -f1))"
