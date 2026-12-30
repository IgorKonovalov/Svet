#!/bin/bash
# Single entry point for per-phase, single-soak and tip checks (Plan 0147 Phase 4, Plan 0213).
#
# Counts active `plan-*` worktrees live from `git worktree list --porcelain` (excluding paused
# worktrees holding `<worktree>/live/IDLE`; `SVET_LANE_COUNT` overrides; `0..2` -> `12 16G`,
# `>= 3` -> `4 6G`) and delegates through `lane-run.sh auto` / `lane-check.sh auto` / `perf-lock.sh`
# when the orchestrator harness is linked (falling back to plain cargo/node otherwise).
#
# Usage:
#   scripts/lane.sh new <name> [<base>] [--full-checkout]
#       Creates `.agents/worktrees/<name>` on branch `<name>` from `<base>` (default `main`),
#       wires and verifies `LLM_Skills/link.sh`, seeds `target/guests/*.wasm` when guest/WIT
#       sources match `main`, and configures sparse-checkout on `plan-*` lanes unless
#       `--full-checkout` (`arch-*` keeps a full checkout).
#   scripts/lane.sh phase [--since <rev>] [gpu_a,gpu_b]
#       Runs: cargo fmt --all --check, narrowed test-changed.mjs --clippy,
#             narrowed test-changed.mjs --profile quick, narrowed cargo test --doc on
#             changed library crates, and (when named) RTX gpu_* binaries via lane-check.sh.
#   scripts/lane.sh soak-one <pkg> <binary> <test>
#       Builds and runs one ignored soak/reading test under the perf lock.
#   scripts/lane.sh tip [--since <rev>]
#       Runs sole tests in reach (`--profile gate --sole --since <rev>`, default `main`),
#       `node scripts/ci-cheap.mjs --no-cargo`, and narrowed `cargo doc --no-deps` on
#       changed `crates/*` libraries under `lane-run.sh`.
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
  scripts/lane.sh [--dry-run] new <name> [<base>] [--full-checkout]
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

count_plan_lanes() {
  local gdir=$1 wt="" br="" count=0 line
  check_stanza() {
    if [ -n "$wt" ] && [ -d "$wt" ] && [ ! -e "$wt/live/IDLE" ]; then
      case "${wt##*/}:$br" in
        plan-*:* | *:refs/heads/plan-*) count=$((count + 1)) ;;
      esac
    fi
    wt=""
    br=""
  }
  while IFS= read -r line || [ -n "$line" ]; do
    case "$line" in
      "worktree "*)
        check_stanza
        wt=${line#worktree }
        ;;
      "branch "*)
        br=${line#branch }
        ;;
      "")
        check_stanza
        ;;
    esac
  done < <(git --git-dir="$gdir" worktree list --porcelain 2>/dev/null || true)
  check_stanza
  printf '%s\n' "$count"
}

rm -f "$git_common/svet-lane-count" 2>/dev/null || true
if [ -n "${SVET_LANE_COUNT:-}" ]; then
  nlanes=$SVET_LANE_COUNT
else
  nlanes=$(count_plan_lanes "$git_common")
fi
case $nlanes in '' | *[!0-9]*) nlanes=1 ;; esac
if [ "$nlanes" -ge 3 ]; then
  jobs=4
  mem=6G
else
  jobs=12
  mem=16G
fi
echo "lane-run.sh: auto ($nlanes plan lanes -> $jobs jobs, $mem mem)" >&2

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
    run_cmd "$ref_dir/lane-run.sh" auto "$@"
  else
    run_cmd env CARGO_BUILD_JOBS="$jobs" "$@"
  fi
}

# Print the workspace library crate names reached by the current change (or `--since <rev>`).
# Pass `engine` as `$2` (`tip` mode) to restrict to `crates/*` libraries and omit
# `svet-script-wasm` unless `svet-script-wasm` or `svet` itself changed.
changed_doc_crates() {
  local since_arg=${1:-}
  local mode=${2:-all}
  node --input-type=module -e '
    import { dirname, relative, sep } from "node:path";
    import { execFileSync } from "node:child_process";
    import { readMetadata, selectPackages, withDependents, lastCommit, ROOT } from "./scripts/test-changed.mjs";
    const since = process.argv[1] || "";
    const mode = process.argv[2] || "all";
    const git = (...a) => execFileSync("git", a, { cwd: ROOT, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] }).split("\n").filter(Boolean);
    let files = new Set([...git("diff", "--name-only", "HEAD"), ...git("ls-files", "--others", "--exclude-standard")]);
    if (since) {
      const base = git("merge-base", since, "HEAD")[0];
      if (base) for (const f of git("diff", "--name-only", base, "HEAD")) files.add(f);
    }
    if (!since && files.size === 0) ({ files } = lastCommit(ROOT));
    const metadata = readMetadata(ROOT);
    const { everything, selected } = selectPackages(metadata, files, ROOT);
    const isEngine = (p) => relative(ROOT, dirname(p.manifest_path)).split(sep).join("/").startsWith("crates/");
    const hasLib = (p) => p.targets.some((t) => t.kind.includes("lib")) && (mode !== "engine" || isEngine(p));
    const wantsWasm = mode !== "engine" || selected.has("svet-script-wasm") || selected.has("svet");
    let pkgs = [];
    if (mode === "engine") {
      const engineSelected = [...selected].filter((name) => {
        const p = metadata.packages.find((m) => m.name === name);
        return p && isEngine(p);
      });
      if (everything) {
        pkgs = metadata.packages.filter(hasLib).map((p) => p.name);
      } else if (engineSelected.length > 0) {
        const reach = new Set(withDependents(metadata, engineSelected));
        pkgs = metadata.packages.filter((p) => reach.has(p.name) && hasLib(p)).map((p) => p.name);
      }
      if (!wantsWasm) pkgs = pkgs.filter((n) => n !== "svet-script-wasm");
      else if (selected.has("svet") && !pkgs.includes("svet-script-wasm")) pkgs.push("svet-script-wasm");
      pkgs.sort();
    } else if (everything) {
      pkgs = metadata.packages.filter(hasLib).map((p) => p.name).sort();
    } else if (selected.size > 0) {
      const reach = new Set(withDependents(metadata, [...selected]));
      pkgs = metadata.packages.filter((p) => reach.has(p.name) && hasLib(p)).map((p) => p.name).sort();
    }
    if (pkgs.length) process.stdout.write(pkgs.join("\n") + "\n");
  ' "$since_arg" "$mode"
}

case "$cmd" in
  new)
    full_checkout=0
    name=""
    base=""
    while [ $# -gt 0 ]; do
      case "$1" in
        --full-checkout)
          full_checkout=1
          shift
          ;;
        -*)
          usage
          ;;
        *)
          if [ -z "$name" ]; then
            name=$1
          elif [ -z "$base" ]; then
            base=$1
          else
            usage
          fi
          shift
          ;;
      esac
    done
    [ -n "$name" ] || usage
    case "$name" in */* | .*) echo "lane.sh: invalid lane name '$name'" >&2; exit 2 ;; esac
    base=${base:-main}
    main_root=$(dirname "$git_common")
    wt="$main_root/.agents/worktrees/$name"
    sparse=0
    case "$name:$full_checkout" in
      plan-*:0) sparse=1 ;;
    esac

    if [ "$dry_run" != 1 ]; then
      mkdir -p "$main_root/.agents/worktrees"
    fi
    if [ "$sparse" = 1 ]; then
      run_cmd git -C "$main_root" config extensions.worktreeConfig true
      run_cmd git -C "$main_root" worktree add --no-checkout -b "$name" "$wt" "$base"
      run_cmd git -C "$wt" sparse-checkout set --no-cone '/*' '!/docs/plans/done/' '!/docs/reviews/' '!/docs/images/' '!/site/'
      run_cmd git -C "$wt" checkout
    else
      run_cmd git -C "$main_root" worktree add -b "$name" "$wt" "$base"
    fi

    link_sh=${SVET_LINK_SH:-"$HOME/Work/LLM_Skills/link.sh"}
    if [ "$dry_run" != 1 ] && [ ! -x "$link_sh" ]; then
      echo "lane.sh: missing executable $link_sh" >&2
      exit 1
    fi
    run_cmd "$link_sh" voxel-engine "$wt"
    run_cmd "$link_sh" --check voxel-engine "$wt"

    if [ "$dry_run" = 1 ]; then
      echo "lane.sh: seed $wt/target/guests/*.wasm from $main_root/target/guests when guest/WIT paths match main" >&2
    elif compgen -G "$main_root/target/guests/*.wasm" >/dev/null; then
      cmp_ref="main"
      git -C "$wt" rev-parse --verify --quiet main >/dev/null || cmp_ref="$base"
      if git -C "$wt" diff --quiet "$cmp_ref" -- crates/svet-script-wasm/guests apps/flythrough/logic crates/svet-script-wasm/wit; then
        mkdir -p "$wt/target/guests"
        cp -p "$main_root/target/guests/"*.wasm "$wt/target/guests/"
        echo "lane.sh: seeded $(ls -1 "$wt/target/guests/"*.wasm | wc -l) guest .wasm artifact(s) into $wt/target/guests/" >&2
      fi
    fi
    ;;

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
        run_cmd "$ref_dir/lane-check.sh" auto "$gpu_bins"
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
        "$ref_dir/lane-run.sh" auto \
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
        "$ref_dir/lane-run.sh" auto \
        node scripts/test-changed.mjs --profile gate --sole --since "$since"
    else
      lane_run node scripts/test-changed.mjs --profile gate --sole --since "$since"
    fi
    run_cmd node scripts/ci-cheap.mjs --no-cargo
    tip_docs=()
    while IFS= read -r crate; do
      [ -n "$crate" ] && tip_docs+=("$crate")
    done < <(changed_doc_crates "$since" engine)
    if [ "${#tip_docs[@]}" -gt 0 ]; then
      doc_args=()
      doc_feats=()
      has_wasm=0
      for c in "${tip_docs[@]}"; do
        doc_args+=(-p "$c")
        [ "$c" = "svet-script-wasm" ] && has_wasm=1
      done
      for c in "${tip_docs[@]}"; do
        case "$c" in
          svet)
            [ "$has_wasm" = 1 ] && doc_feats+=("svet/script-wasm")
            doc_feats+=("svet/profiler")
            ;;
          svet-runtime)
            doc_feats+=("svet-runtime/profiler")
            ;;
          svet-script-wasm)
            doc_feats+=("svet-script-wasm/host" "svet-script-wasm/guest")
            ;;
        esac
      done
      if [ "${#doc_feats[@]}" -gt 0 ]; then
        IFS=, eval 'feat_csv="${doc_feats[*]}"'
        doc_args+=(--features "$feat_csv")
      fi
      lane_run env RUSTDOCFLAGS="-D warnings" cargo doc --no-deps "${doc_args[@]}"
    else
      echo "lane.sh: no crates/* library changed, skipping cargo doc --no-deps" >&2
    fi
    ;;

  *)
    usage
    ;;
esac
