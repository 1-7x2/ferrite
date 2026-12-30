#!/bin/sh
# Installs the newest Ferrite binary for macOS or Linux from GitHub Releases, verifies its SHA-256 checksum,
# and places it in ~/.local/bin/ferrite:
#   curl -fsSL https://raw.githubusercontent.com/1-7x2/ferrite/main/install.sh | sh
# Run it again any time to update. Windows: install.ps1.
set -eu

say() { printf '%s\n' "$*"; }
fail() {
  printf 'Ferrite was not installed: %s.\n' "$*" >&2
  printf 'Download manually from: https://github.com/1-7x2/ferrite/releases/latest\n' >&2
  exit 1
}

get() {
  if command -v curl >/dev/null 2>&1; then
    if [ -n "${3:-}" ]; then curl -fsSL --retry 3 -o "$2" "$1"; else curl -fL --retry 3 --progress-bar -o "$2" "$1"; fi
  elif command -v wget >/dev/null 2>&1; then
    wget -q -O "$2" "$1"
  else
    fail 'curl or wget is required'
  fi
}

sha256() {
  if command -v sha256sum >/dev/null 2>&1; then
    sha256sum "$1" | cut -d ' ' -f 1
  else
    shasum -a 256 "$1" | cut -d ' ' -f 1
  fi
}

main() {
  from="${FERRITE_INSTALL_FROM:-https://github.com/1-7x2/ferrite/releases/latest/download}"
  install_dir="${FERRITE_INSTALL_DIR:-$HOME/.local/bin}"
  os="${FERRITE_INSTALL_OS:-$(uname -s)}"
  arch="${FERRITE_INSTALL_ARCH:-$(uname -m)}"

  case "$os" in
    Darwin)
      if [ "$arch" = arm64 ] || [ "$(sysctl -n sysctl.proc_translated 2>/dev/null || true)" = 1 ]; then
        cpu=arm64
      else
        cpu=x64
      fi
      want="ferrite-[0-9.]*-macos-$cpu"
      ;;
    Linux)
      case "$arch" in
        x86_64 | amd64) ;;
        *) fail "no prebuilt binary for architecture $arch yet (build from source with cargo)" ;;
      esac
      want='ferrite-[0-9.]*-linux-x64'
      ;;
    MINGW* | MSYS* | CYGWIN*)
      fail 'on Windows, run in PowerShell instead: irm https://raw.githubusercontent.com/1-7x2/ferrite/main/install.ps1 | iex'
      ;;
    *)
      fail "no prebuilt binary for $os yet (build from source with cargo)"
      ;;
  esac

  dir="$(mktemp -d "${TMPDIR:-/tmp}/ferrite-install.XXXXXX")"
  trap 'rm -rf "$dir"' EXIT
  trap 'exit 130' INT TERM

  get "$from/SHA256SUMS" "$dir/SHA256SUMS" quiet || fail 'could not reach GitHub Releases'
  line="$(tr -d '\r' < "$dir/SHA256SUMS" | grep -E "^[0-9a-fA-F]{64} [ *]$want\$" | head -n 1)" || true
  [ -n "$line" ] || fail "the latest release has no binary matching $want"

  sum="$(printf '%s' "$line" | cut -c 1-64 | tr 'A-F' 'a-f')"
  name="$(printf '%s' "$line" | cut -c 67-)"
  ver="$(printf '%s' "$name" | sed 's/^ferrite-\([0-9.]*\)-.*/\1/')"

  say "Downloading Ferrite $ver..."
  get "$from/$name" "$dir/$name" || fail 'download stopped'
  [ "$(sha256 "$dir/$name")" = "$sum" ] || fail 'download is damaged: SHA-256 checksum mismatch'

  mkdir -p "$install_dir"
  cp "$dir/$name" "$install_dir/ferrite"
  chmod +x "$install_dir/ferrite"
  say "Installed Ferrite $ver to $install_dir/ferrite"
  "$install_dir/ferrite" --version

  case ":${PATH:-}:" in
    *":$install_dir:"*) ;;
    *) say "Add to your PATH: export PATH=\"$install_dir:\$PATH\"" ;;
  esac

  if ! command -v rustc >/dev/null 2>&1; then
    say "Note: install Rust (https://rustup.rs) so 'ferrite run' and 'ferrite test' can compile native binaries."
  fi
}

main
