#!/usr/bin/env bash
# Installs this repo's developer tools in one step, each at an exact version: the Rust
# toolchain rust-toolchain.toml pins (through rustup) with the wasm32-wasip2 target the logic
# components build for (scripts/build-guests.sh), cargo-nextest and cargo-deny (the checks),
# cargo-about at the version .github/workflows/release.yml pins (the tester's notices), and
# Tracy through scripts/install-tracy.sh (the profiler-tracy feature's viewer). A cargo tool
# already installed at its pinned version is skipped. Nothing comes from a distro package
# manager: rustup must already be installed, the system libraries the build links are listed
# below as a note only, and Windows needs nothing beyond the MSVC toolchain rustup asks for.
#
# Works on Linux, macOS (`Darwin`), and Windows under Git Bash (MSYS or Cygwin), told apart by
# `uname -s`. On macOS `install-tracy.sh` is skipped (install Tracy separately if needed).
#
# Usage: scripts/setup-dev.sh [--dry-run] [--no-tracy] [--tools-only] [--jobs N]
#   --dry-run     prints every pin it would install (and install-tracy.sh's, through its own
#                 --dry-run), installs nothing, exits 0
#   --no-tracy    skips Tracy
#   --tools-only  passed to install-tracy.sh: tracy-capture and tracy-csvexport only, no GUI
#   --jobs N      passed to install-tracy.sh: parallel build jobs
set -euo pipefail

# The cargo tools: package, exact version, the cargo subcommand that reports it, extra
# install flags. Bump a version here and nowhere else (cargo-about's must match release.yml).
CARGO_TOOLS=(
  "cargo-nextest 0.9.148 nextest"
  "cargo-deny 0.20.2 deny"
  "cargo-about 0.9.3 about --features=cli"
)
WASM_TARGET=wasm32-wasip2

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
dry_run=0
tracy=1
tracy_args=()
while [ $# -gt 0 ]; do
  case "$1" in
    --dry-run) dry_run=1 ;;
    --no-tracy) tracy=0 ;;
    --tools-only) tracy_args+=(--tools-only) ;;
    --jobs) tracy_args+=(--jobs "$2"); shift ;;
    *) echo "setup-dev: unknown argument $1" >&2; exit 2 ;;
  esac
  shift
done

case "$(uname -s)" in
  MINGW* | MSYS* | CYGWIN*) platform=windows ;;
  Darwin) platform=macos ;;
  *) platform=linux ;;
esac

# The pinned channel and components, read from rust-toolchain.toml.
toolchain_file="$root/rust-toolchain.toml"
channel="$(sed -n 's/^channel *= *"\(.*\)"/\1/p' "$toolchain_file")"
components="$(sed -n 's/^components *= *\[\(.*\)\]/\1/p' "$toolchain_file" | tr -d '" ' | tr ',' ' ')"
if [ -z "$channel" ]; then
  echo "setup-dev: no channel in $toolchain_file" >&2
  exit 1
fi

sccache_cfg="${XDG_CONFIG_HOME:-$HOME/.config}/sccache/config"

if [ "$dry_run" = 1 ]; then
  echo "setup-dev: dry run on $platform; nothing is installed"
  echo "  rust     $channel (rust-toolchain.toml) components: $components; target $WASM_TARGET"
  for t in "${CARGO_TOOLS[@]}"; do
    read -r pkg ver _ flags <<<"$t"
    echo "  cargo    $pkg =$ver  cargo install --locked --version =$ver${flags:+ $flags} $pkg"
  done
  echo "  sccache  20 GiB disk cache config at $sccache_cfg (when missing)"
else
  if [ ! -f "$sccache_cfg" ]; then
    mkdir -p "$(dirname "$sccache_cfg")"
    printf '[cache.disk]\nsize = 21474836480\n' >"$sccache_cfg"
    echo "setup-dev: wrote 20 GiB sccache config to $sccache_cfg"
  fi
  command -v rustup >/dev/null || {
    echo "setup-dev: rustup is not on PATH; install it from https://rustup.rs and run again" >&2
    exit 1
  }
  comp_args=()
  for c in $components; do comp_args+=(--component "$c"); done
  rustup toolchain install "$channel" --profile minimal ${comp_args[@]+"${comp_args[@]}"}
  rustup target add --toolchain "$channel" "$WASM_TARGET"

  # The repo root's rust-toolchain.toml picks the pinned toolchain for every cargo call below.
  cd "$root"
  for t in "${CARGO_TOOLS[@]}"; do
    read -r pkg ver sub flags <<<"$t"
    have="$(cargo "$sub" --version 2>/dev/null | head -n 1 || true)"
    if [ "$have" = "$pkg $ver" ]; then
      echo "setup-dev: $pkg $ver already installed"
      continue
    fi
    # shellcheck disable=SC2086 # $flags is empty or one flag
    cargo install --locked --version "=$ver" $flags "$pkg"
  done
fi

if [ "$platform" = macos ]; then
  echo "setup-dev: Tracy skipped on macOS (install Tracy separately if using --features profiler-tracy)"
elif [ "$tracy" = 1 ]; then
  if [ "$dry_run" = 1 ]; then tracy_args+=(--dry-run); fi
  bash "$root/scripts/install-tracy.sh" ${tracy_args[@]+"${tracy_args[@]}"}
else
  echo "setup-dev: Tracy skipped (--no-tracy)"
fi

if [ "$platform" = linux ]; then
  echo "setup-dev: not installed here, from the system's own packages (docs/development.md,"
  echo "  Building): clang mold pkg-config libxkbcommon-dev libwayland-dev mesa-vulkan-drivers"
  echo "  libasound2-dev libudev-dev on Debian or Ubuntu"
elif [ "$platform" = macos ]; then
  echo "setup-dev: macOS needs only Xcode Command Line Tools (xcode-select --install)"
else
  echo "setup-dev: Windows needs nothing beyond the MSVC build tools rustup asks for"
fi
