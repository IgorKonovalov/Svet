#!/bin/bash
# Single entry point for per-phase, single-soak and tip checks (Plan 0147 Phase 4).
#
# Reads `.git/svet-lane-count` from the common git directory (defaulting to 1 -> `12 16G`,
# `>= 3` -> `4 6G`) and delegates through `lane-run.sh` / `lane-check.sh` / `perf-lock.sh`
# when the orchestrator harness is linked (falling back to plain cargo/node otherwise).
#
# Usage:
#   scripts/lane.sh phase [--since <rev>] [gpu_a,gpu_b]
#       Runs: cargo fmt --all --check, narrowed test-changed.mjs --clippy,
#             narrowed test-changed.mjs --profile quick, narrowed cargo test --doc on
#             changed library crates, and (when named) RTX gpu_* binaries via lane-check.sh.
#   scripts/lane.sh soak-one <pkg> <binary> <test>
#       Builds and runs one ignored soak/reading test under the perf lock.
#   scripts/lane.sh tip [--since <rev>]
#       Runs sole tests in reach (`--profile gate --sole --since <rev>`, default `main`)
#       and `node scripts/ci-cheap.mjs`.
#
# Pass `--dry-run` before the subcommand (or set `LANE_DRY_RUN=1`) to print the commands
# without running them. Exit: the first failing step's status, or 2 on a usage error.

set -euo pipefail

dry_run=${LANE_DRY_RUN:-0}
if [ "${1:-}" = "--dry-run" ]; then
  dry_run=1
  shift
fi

usage() {
  cat >&2 <<'EOF'
usage:
  scripts/lane.sh [--dry-run] phase [--since <rev>] [gpu_a,gpu_b]
  scripts/lane.sh [--dry-run] soak-one <pkg> <binary> <test>
  scripts/lane.sh [--dry-run] tip [--since <rev>]
EOF
  exit 2
}

[ $# -ge 1 ] || usage
cmd=$1
shift

root=$(git rev-parse --show-toplevel)
git_common=$(readlink -f "$(git -C "$root" rev-parse --git-common-dir)")
cd "$root"

nlanes=$(cat "$git_common/svet-lane-count" 2>/dev/null || echo 1)
case $nlanes in '' | *[!0-9]*) nlanes=1 ;; esac
if [ "$nlanes" -ge 3 ]; then
  jobs=4
  mem=6G
else
  jobs=12
  mem=16G
fi

# Locate orchestrator helper scripts when the harness is linked in this checkout or main repo.
ref_dir=""
for candidate in \
  "$root/.agents/plugins/voxel-engine/skills/orchestrate/references" \
  "$(dirname "$git_common")/.agents/plugins/voxel-engine/skills/orchestrate/references"; do
  if [ -x "$candidate/lane-run.sh" ]; then
    ref_dir=$candidate
    break
  fi
done

run_cmd() {
  echo "lane.sh: $*" >&2
  if [ "$dry_run" = 1 ]; then
    return 0
  fi
  "$@"
}

lane_run() {
  if [ -n "$ref_dir" ]; then
    run_cmd "$ref_dir/lane-run.sh" "$jobs" "$mem" "$@"
  else
    run_cmd env CARGO_BUILD_JOBS="$jobs" "$@"
  fi
}

# Print the workspace library crate names reached by the current change (or `--since <rev>`).
changed_doc_crates() {
  local since_arg=${1:-}
  node --input-type=module -e '
    import { execFileSync } from "node:child_process";
    import { readMetadata, selectPackages, withDependents, lastCommit, ROOT } from "./scripts/test-changed.mjs";
    const since = process.argv[1] || "";
    const git = (...a) => execFileSync("git", a, { cwd: ROOT, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] }).split("\n").filter(Boolean);
    let files = new Set([...git("diff", "--name-only", "HEAD"), ...git("ls-files", "--others", "--exclude-standard")]);
    if (since) {
      const base = git("merge-base", since, "HEAD")[0];
      for (const f of git("diff", "--name-only", base, "HEAD")) files.add(f);
    }
    if (files.size === 0) ({ files } = lastCommit(ROOT));
    const metadata = readMetadata(ROOT);
    const { everything, selected } = selectPackages(metadata, files, ROOT);
    const hasLib = (p) => p.targets.some((t) => t.kind.includes("lib"));
    let pkgs = [];
    if (everything) pkgs = metadata.packages.filter(hasLib).map((p) => p.name).sort();
    else if (selected.size > 0) {
      const reach = new Set(withDependents(metadata, [...selected]));
      pkgs = metadata.packages.filter((p) => reach.has(p.name) && hasLib(p)).map((p) => p.name).sort();
    }
    if (pkgs.length) process.stdout.write(pkgs.join("\n") + "\n");
  ' "$since_arg"
}

case "$cmd" in
  phase)
    since=""
    gpu_bins=""
    while [ $# -gt 0 ]; do
      case "$1" in
        --since)
          [ $# -ge 2 ] || usage
          since=$2
          shift 2
          ;;
        --since=*)
          since=${1#--since=}
          shift
          ;;
        -*)
          usage
          ;;
        *)
          [ -z "$gpu_bins" ] || usage
          gpu_bins=$1
          shift
          ;;
      esac
    done
    since_flags=()
    [ -n "$since" ] && since_flags=(--since "$since")

    echo "lane.sh: phase (lanes=$nlanes -> jobs=$jobs mem=$mem)" >&2
    run_cmd cargo fmt --all --check
    lane_run node scripts/test-changed.mjs --clippy ${since_flags[@]+"${since_flags[@]}"}
    lane_run node scripts/test-changed.mjs --profile quick ${since_flags[@]+"${since_flags[@]}"}

    doc_crates=()
    while IFS= read -r crate; do
      [ -n "$crate" ] && doc_crates+=("$crate")
    done < <(changed_doc_crates "$since")
    if [ "${#doc_crates[@]}" -gt 0 ]; then
      doc_args=()
      for c in "${doc_crates[@]}"; do doc_args+=(-p "$c"); done
      lane_run cargo test --doc "${doc_args[@]}"
    else
      echo "lane.sh: no library crate changed, skipping cargo test --doc" >&2
    fi

    if [ -n "$gpu_bins" ]; then
      if [ -n "$ref_dir" ] && [ -x "$ref_dir/lane-check.sh" ]; then
        run_cmd "$ref_dir/lane-check.sh" "$jobs" "$mem" "$gpu_bins"
      else
        lane_run node scripts/test-changed.mjs --adapter rtx --profile gpu --binaries "$gpu_bins" ${since_flags[@]+"${since_flags[@]}"}
      fi
    fi
    ;;

  soak-one)
    [ $# -eq 3 ] || usage
    pkg=$1
    binary=$2
    test_name=$3
    echo "lane.sh: soak-one $pkg::$binary $test_name (lanes=$nlanes -> jobs=$jobs mem=$mem)" >&2
    filter="binary(=$binary) & test(/(^|::)$test_name$/)"
    lane_run cargo nextest run -p "$pkg" --profile soak --test "$binary" --no-run
    if [ -n "$ref_dir" ] && [ -x "$ref_dir/perf-lock.sh" ]; then
      run_cmd "$ref_dir/perf-lock.sh" shared env LANE_SLOT=gpu \
        "$ref_dir/lane-run.sh" "$jobs" "$mem" \
        env SVET_REQUIRE_SOFTWARE_ADAPTER=1 \
        cargo nextest run -p "$pkg" --profile soak --test "$binary" \
        --run-ignored only -E "$filter" --no-fail-fast
    else
      run_cmd env CARGO_BUILD_JOBS="$jobs" SVET_REQUIRE_SOFTWARE_ADAPTER=1 \
        cargo nextest run -p "$pkg" --profile soak --test "$binary" \
        --run-ignored only -E "$filter" --no-fail-fast
    fi
    ;;

  tip)
    since="main"
    while [ $# -gt 0 ]; do
      case "$1" in
        --since)
          [ $# -ge 2 ] || usage
          since=$2
          shift 2
          ;;
        --since=*)
          since=${1#--since=}
          shift
          ;;
        *)
          usage
          ;;
      esac
    done
    echo "lane.sh: tip --since $since (lanes=$nlanes -> jobs=$jobs mem=$mem)" >&2
    lane_run node scripts/test-changed.mjs --profile gate --sole --since "$since" -- --no-run
    if [ -n "$ref_dir" ] && [ -x "$ref_dir/perf-lock.sh" ]; then
      run_cmd "$ref_dir/perf-lock.sh" shared env LANE_SLOT=gpu \
        "$ref_dir/lane-run.sh" "$jobs" "$mem" \
        node scripts/test-changed.mjs --profile gate --sole --since "$since"
    else
      lane_run node scripts/test-changed.mjs --profile gate --sole --since "$since"
    fi
    run_cmd node scripts/ci-cheap.mjs
    ;;

  *)
    usage
    ;;
esac
