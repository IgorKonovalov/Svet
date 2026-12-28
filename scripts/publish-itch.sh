#!/usr/bin/env bash
# Idempotent itch.io multi-platform distribution script for svet-tester (ADR-0145, Plan 0206).
#
#   scripts/publish-itch.sh --dry-run (--dir <DIR> | --tag v<X.Y.Z>) [--version <X.Y.Z>]
#   scripts/publish-itch.sh --live    (--dir <DIR> | --tag v<X.Y.Z>) [--version <X.Y.Z>]
#
# Environment:
#   SVET_ITCH_TARGET  itch.io target "<owner>/<project>" (default: svetengine/svet)
#   SVET_GH_REPO      GitHub repo for `gh release download` (default: IgorKonovalov/Svet)
#   SVET_BUTLER_BIN   path to butler executable (default: butler)
#
# Validates all four release.yml svet-tester archives, unpacks each archive's inner
# `svet-tester-<ver>-<channel>` payload directory into a clean staging folder so itch.io
# Wharf delta-patching and web zip downloads avoid nested folders while preserving Unix
# executable permissions, verifies required top-level files, and pushes channels:
#   linux-x86_64    <- svet-tester-<ver>-linux-x86_64.tar.gz
#   windows-x86_64  <- svet-tester-<ver>-windows-x86_64.zip
#   macos-aarch64   <- svet-tester-<ver>-macos-aarch64.tar.gz
#   macos-x86_64    <- svet-tester-<ver>-macos-x86_64.tar.gz
set -euo pipefail

usage() {
  cat >&2 <<'EOF'
Usage: scripts/publish-itch.sh (--dry-run | --live) (--dir <DIR> | --tag v<X.Y.Z>) [--version <X.Y.Z>]
EOF
  exit 2
}

mode=""
src_dir=""
tag=""
version_override=""

while [ $# -gt 0 ]; do
  case "$1" in
    --dry-run)
      [ -z "$mode" ] || usage
      mode="dry-run"
      ;;
    --live)
      [ -z "$mode" ] || usage
      mode="live"
      ;;
    --dir)
      shift
      [ $# -gt 0 ] || usage
      src_dir="$1"
      ;;
    --tag)
      shift
      [ $# -gt 0 ] || usage
      tag="$1"
      ;;
    --version)
      shift
      [ $# -gt 0 ] || usage
      version_override="$1"
      ;;
    -h|--help)
      usage
      ;;
    *)
      echo "publish-itch: unknown argument: $1" >&2
      usage
      ;;
  esac
  shift
done

[ -n "$mode" ] || usage
if [ -n "$src_dir" ] && [ -n "$tag" ]; then
  echo "publish-itch: pass either --dir or --tag, not both" >&2
  exit 2
fi
if [ -z "$src_dir" ] && [ -z "$tag" ]; then
  echo "publish-itch: one of --dir <DIR> or --tag v<X.Y.Z> is required" >&2
  exit 2
fi

root=$(cd "$(dirname "$0")/.." && pwd)
target=${SVET_ITCH_TARGET:-svetengine/svet}
gh_repo=${SVET_GH_REPO:-IgorKonovalov/Svet}
butler_bin=${SVET_BUTLER_BIN:-butler}

if [ -n "$version_override" ]; then
  version="${version_override#v}"
elif [ -n "$tag" ]; then
  case "$tag" in
    v*) version="${tag#v}" ;;
    *)
      echo "publish-itch: --tag must start with 'v' (e.g. v0.102.0), got $tag" >&2
      exit 2
      ;;
  esac
else
  version=$(grep -m1 '^version = ' "$root/Cargo.toml" | sed 's/^version = "\(.*\)"/\1/')
fi

if ! printf '%s' "$version" | grep -Eq '^[0-9]+\.[0-9]+\.[0-9]+([-.][0-9A-Za-z.]+)?$'; then
  echo "publish-itch: invalid version '$version'" >&2
  exit 2
fi

if [ "$mode" = "live" ] && ! command -v "$butler_bin" >/dev/null 2>&1; then
  echo "publish-itch: butler executable '$butler_bin' not found on PATH" >&2
  exit 1
fi

stage=$(mktemp -d)
trap 'rm -rf "$stage"' EXIT

if [ -n "$tag" ]; then
  if ! command -v gh >/dev/null 2>&1; then
    echo "publish-itch: gh CLI not found on PATH (needed for --tag $tag)" >&2
    exit 1
  fi
  src_dir="$stage/downloads"
  mkdir -p "$src_dir"
  echo "=== Downloading release $tag from $gh_repo ==="
  gh release download "$tag" --repo "$gh_repo" --dir "$src_dir" \
    --pattern "svet-tester-${version}-linux-x86_64.tar.gz" \
    --pattern "svet-tester-${version}-windows-x86_64.zip" \
    --pattern "svet-tester-${version}-macos-aarch64.tar.gz" \
    --pattern "svet-tester-${version}-macos-x86_64.tar.gz"
else
  if [ ! -d "$src_dir" ]; then
    echo "publish-itch: archive directory does not exist: $src_dir" >&2
    exit 1
  fi
  src_dir=$(cd "$src_dir" && pwd)
fi

unpack_zip() {
  local archive=$1
  local dest=$2
  if command -v unzip >/dev/null 2>&1; then
    unzip -q "$archive" -d "$dest"
  elif command -v 7z >/dev/null 2>&1; then
    7z x -bd -o"$dest" "$archive" >/dev/null
  elif command -v bsdtar >/dev/null 2>&1; then
    bsdtar -xf "$archive" -C "$dest"
  elif command -v python3 >/dev/null 2>&1; then
    python3 -m zipfile -e "$archive" "$dest"
  else
    echo "publish-itch: no zip extractor found (need unzip, 7z, bsdtar or python3)" >&2
    exit 1
  fi
}

channels=(linux-x86_64 windows-x86_64 macos-aarch64 macos-x86_64)

echo "=== publish-itch ($mode): target=$target version=$version ==="

# Pass 1: validate every archive, unpack its inner payload folder, and verify contents
# before pushing any channel so partial pushes never happen on a broken release bundle.
for channel in "${channels[@]}"; do
  if [ "$channel" = "windows-x86_64" ]; then
    ext="zip"
    exe=".exe"
  else
    ext="tar.gz"
    exe=""
  fi
  stem="svet-tester-${version}-${channel}"
  archive="$src_dir/${stem}.${ext}"

  if [ ! -f "$archive" ]; then
    echo "publish-itch: missing expected archive: $archive" >&2
    exit 1
  fi

  unpack_root="$stage/unpack-${channel}"
  mkdir -p "$unpack_root"
  if [ "$ext" = "zip" ]; then
    unpack_zip "$archive" "$unpack_root"
  else
    tar -xzf "$archive" -C "$unpack_root"
  fi

  payload="$unpack_root/$stem"
  if [ ! -d "$payload" ]; then
    echo "publish-itch: archive $archive did not unpack inner directory $stem/" >&2
    exit 1
  fi

  for req in "svet-tester${exe}" "flythrough${exe}" "assets/materials.txt" "README-TESTER.txt" "THIRD-PARTY-NOTICES.txt"; do
    if [ ! -f "$payload/$req" ]; then
      echo "publish-itch: $channel payload missing required file: $req" >&2
      exit 1
    fi
  done

  if [ "$channel" != "windows-x86_64" ]; then
    for bin in svet-tester flythrough; do
      if [ ! -x "$payload/$bin" ]; then
        echo "publish-itch: $channel binary is not executable: $bin" >&2
        exit 1
      fi
    done
  fi

  if grep -q '@[A-Z_]*@' "$payload/README-TESTER.txt"; then
    echo "publish-itch: $channel README-TESTER.txt still contains template placeholders" >&2
    exit 1
  fi

  readme_head=$(head -n 1 "$payload/README-TESTER.txt")
  case "$readme_head" in
    "svet-tester ${version} "*|"svet-tester ${version}")
      ;;
    *)
      echo "publish-itch: $channel README-TESTER.txt version mismatch (expected 'svet-tester ${version}', got '${readme_head}')" >&2
      exit 1
      ;;
  esac

  echo "verified $channel -> $stem/ (top-level binaries + assets + docs)"
done

# Pass 2: dry-run preview or live butler push for all four channels.
for channel in "${channels[@]}"; do
  stem="svet-tester-${version}-${channel}"
  payload="$stage/unpack-${channel}/$stem"
  if [ "$mode" = "dry-run" ]; then
    echo "[dry-run] $butler_bin push \"$payload\" \"${target}:${channel}\" --userversion \"${version}\""
  else
    echo "pushing ${target}:${channel} (userversion ${version})..."
    "$butler_bin" push "$payload" "${target}:${channel}" --userversion "$version"
  fi
done

echo "publish-itch: $mode complete for $target at $version (4 channels)"
