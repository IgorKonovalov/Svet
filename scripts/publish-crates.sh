#!/usr/bin/env bash
# Topological crates.io packaging and publication script for Svet (ADR-0145, Plan 0206).
#
#   scripts/publish-crates.sh --dry-run [--allow-dirty]
#   scripts/publish-crates.sh --live
#
# Publishes the 12 workspace library crates in topological rank order:
#   Rank 0: svet-world svet-app
#   Rank 1: svet-sim svet-entity svet-audio svet-net
#   Rank 2: svet-assets svet-physics svet-script-wasm svet-render
#   Rank 3: svet-runtime
#   Rank 4: svet
#
# --dry-run runs check-publish-hygiene.mjs, packages all 12 .crate tarballs checking the
# < 4 MiB compressed cap and required/excluded file lists, and runs multi-package
# `cargo publish --dry-run` across all 12 crates in topological order.
#
# --live requires a clean git tree, runs the same hygiene and tarball checks, skips any crate
# already present at the workspace version in the crates.io sparse index (making interrupted
# or rate-limited runs safely resumable), publishes each unpublished crate, and polls the
# sparse index with bounded backoff before moving to dependent ranks.
set -euo pipefail

usage() {
  echo "Usage: scripts/publish-crates.sh (--dry-run [--allow-dirty] | --live)" >&2
  exit 2
}

mode=""
allow_dirty=""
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
    --allow-dirty)
      allow_dirty="--allow-dirty"
      ;;
    -h|--help)
      usage
      ;;
    *)
      echo "publish-crates: unknown argument: $1" >&2
      usage
      ;;
  esac
  shift
done

[ -n "$mode" ] || usage
if [ "$mode" = "live" ] && [ -n "$allow_dirty" ]; then
  echo "publish-crates: --allow-dirty is only permitted with --dry-run" >&2
  exit 2
fi

root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"

version=$(grep -m1 '^version = ' "$root/Cargo.toml" | sed 's/^version = "\(.*\)"/\1/')
max_bytes=$((4 * 1024 * 1024))

# Topological publish ranks (ADR-0145).
ranks=(
  "svet-world svet-app"
  "svet-sim svet-entity svet-audio svet-net"
  "svet-assets svet-physics svet-script-wasm svet-render"
  "svet-runtime"
  "svet"
)

all_crates=()
pkg_flags=()
for rank in "${ranks[@]}"; do
  for crate in $rank; do
    all_crates+=("$crate")
    pkg_flags+=(-p "$crate")
  done
done

sparse_index_url() {
  local name
  name=$(printf '%s' "$1" | tr '[:upper:]' '[:lower:]')
  local len=${#name}
  if [ "$len" -eq 1 ]; then
    printf 'https://index.crates.io/1/%s' "$name"
  elif [ "$len" -eq 2 ]; then
    printf 'https://index.crates.io/2/%s' "$name"
  elif [ "$len" -eq 3 ]; then
    printf 'https://index.crates.io/3/%s/%s' "${name:0:1}" "$name"
  else
    printf 'https://index.crates.io/%s/%s/%s' "${name:0:2}" "${name:2:2}" "$name"
  fi
}

is_published() {
  local crate=$1
  local url
  url=$(sparse_index_url "$crate")
  local body
  body=$(curl -fsSL "$url" 2>/dev/null || true)
  printf '%s\n' "$body" | grep -Fq "\"vers\":\"$version\""
}

wait_for_index() {
  local crate=$1
  local max_wait=${SVET_INDEX_WAIT_SECS:-180}
  local waited=0
  local step=5
  while [ "$waited" -lt "$max_wait" ]; do
    if is_published "$crate"; then
      echo "index ready: $crate $version (${waited}s)"
      return 0
    fi
    sleep "$step"
    waited=$((waited + step))
    if [ "$step" -lt 10 ]; then
      step=10
    fi
  done
  echo "publish-crates: timed out after ${max_wait}s waiting for $crate $version in sparse index" >&2
  return 1
}

check_tarball_contents() {
  local crate=$1
  local listing
  listing=$(cargo package --list -p "$crate" $allow_dirty)

  if printf '%s\n' "$listing" | grep -Eq '^(tests/|guests/|live/|assets/.*\.py$)'; then
    echo "publish-crates: $crate .crate includes excluded paths:" >&2
    printf '%s\n' "$listing" | grep -E '^(tests/|guests/|live/|assets/.*\.py$)' >&2
    exit 1
  fi
  if ! printf '%s\n' "$listing" | grep -Fxq 'README.md'; then
    echo "publish-crates: $crate .crate is missing README.md" >&2
    exit 1
  fi
  case "$crate" in
    svet-audio)
      for req in assets/sadie2_d2_48k.hrir assets/LICENSE-SADIE-II.txt; do
        printf '%s\n' "$listing" | grep -Fxq "$req" || {
          echo "publish-crates: svet-audio .crate missing $req" >&2
          exit 1
        }
      done
      ;;
    svet-render)
      for req in assets/blue_noise_128.r8 src/stars_bsc5.bin; do
        printf '%s\n' "$listing" | grep -Fxq "$req" || {
          echo "publish-crates: svet-render .crate missing $req" >&2
          exit 1
        }
      done
      ;;
    svet-script-wasm)
      printf '%s\n' "$listing" | grep -Fxq 'wit/logic.wit' || {
        echo "publish-crates: svet-script-wasm .crate missing wit/logic.wit" >&2
        exit 1
      }
      ;;
  esac
}

echo "=== publish-crates ($mode): svet $version (${#all_crates[@]} crates) ==="
node scripts/check-publish-hygiene.mjs

if [ "$mode" = "live" ] && [ -n "$(git status --porcelain)" ]; then
  echo "publish-crates: git working tree is dirty; commit or stash changes before --live" >&2
  exit 1
fi

echo "=== Packaging ${#all_crates[@]} .crate tarballs and verifying < 4 MiB cap ==="
rm -rf target/package
cargo package --no-verify $allow_dirty "${pkg_flags[@]}"

for crate in "${all_crates[@]}"; do
  tarball="target/package/${crate}-${version}.crate"
  if [ ! -f "$tarball" ]; then
    echo "publish-crates: expected tarball missing: $tarball" >&2
    exit 1
  fi
  bytes=$(wc -c < "$tarball")
  kib=$(( (bytes + 1023) / 1024 ))
  printf '  %-18s %6d KiB (%d bytes)\n' "$crate" "$kib" "$bytes"
  if [ "$bytes" -ge "$max_bytes" ]; then
    echo "publish-crates: $tarball is $bytes bytes (>= 4 MiB cap)" >&2
    exit 1
  fi
  check_tarball_contents "$crate"
done

if [ "$mode" = "dry-run" ]; then
  echo "=== Multi-package topological cargo publish --dry-run ==="
  cargo publish --dry-run $allow_dirty "${pkg_flags[@]}"
  echo "publish-crates: --dry-run passed for all ${#all_crates[@]} crates at $version"
  exit 0
fi

echo "=== Live publication to crates.io in topological rank order ==="
for idx in "${!ranks[@]}"; do
  rank="${ranks[$idx]}"
  echo "--- Rank $idx: $rank ---"
  published_in_rank=()
  for crate in $rank; do
    if is_published "$crate"; then
      echo "skip $crate $version (already on crates.io)"
      continue
    fi
    echo "publishing $crate $version..."
    if ! cargo publish -p "$crate"; then
      echo "publish-crates: failed while publishing $crate $version." >&2
      echo "If you hit a crates.io new-crate burst rate limit, wait for the cooldown and rerun:" >&2
      echo "  scripts/publish-crates.sh --live" >&2
      exit 1
    fi
    published_in_rank+=("$crate")
  done
  for crate in "${published_in_rank[@]}"; do
    wait_for_index "$crate"
  done
done

echo "publish-crates: all ${#all_crates[@]} crates published at $version"
