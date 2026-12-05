#!/bin/bash
# The weekly soak on the dev box: the soak tier of main's tip, in a worktree of its own, under
# the perf lock and a memory cap, with a log and a one-line summary. The dev box's systemd user
# units ~/.config/systemd/user/svet-soak-night.{service,timer} run it from the main checkout on
# Sunday at 03:00 on AC power (`systemctl --user disable --now svet-soak-night.timer` stops
# it); it runs by hand the same way.
#
#   scripts/soak-night.sh [<ref>]        # default main
#   SOAK_DRY=1 scripts/soak-night.sh     # sets up the worktree, prints the cargo commands
#
# 1. Creates, or moves, the worktree SOAK_TREE (default .claude/worktrees/soak-night beside the
#    repository's .git) detached at <ref>: never on a branch, so no lane's branch moves. It does not
#    commit, push or touch the main checkout's files; its own tree is a scratch checkout.
# 2. Builds the logic components and the soak tier outside the lock, in a memory-capped user
#    scope (SOAK_MEM, default 16G; SOAK_JOBS build jobs, default 8; IOWeight 10).
# 3. Waits up to SOAK_LOCK_WAIT_S (default 7200) for the perf lock, then runs
#    `cargo nextest run --workspace --profile soak --run-ignored only --no-fail-fast` under it
#    with SVET_REQUIRE_SOFTWARE_ADAPTER=1, so a GPU test without lavapipe fails, not skips.
# 4. Logs everything to SOAK_LOG_DIR (default ~/Work/svet-soak-logs)/<date>.log, ranks the run's
#    tests with test-times.mjs into <date>-times.txt, and appends one line to summary.txt:
#      <date> <commit> exit <N>: <nextest summary or the step that failed>
# Exit: the nextest run's, or the failing step's.

set -uo pipefail

REPO=$(cd "$(dirname "$(readlink -f "$0")")/.." && pwd)
REF=${1:-main}
COMMON=$(cd "$REPO" && cd "$(git rev-parse --git-common-dir)" && pwd)
TREE=${SOAK_TREE:-$(dirname "$COMMON")/.claude/worktrees/soak-night}
LOGS=${SOAK_LOG_DIR:-$HOME/Work/svet-soak-logs}
JOBS=${SOAK_JOBS:-8}
MEM=${SOAK_MEM:-16G}
LOCK_WAIT_S=${SOAK_LOCK_WAIT_S:-7200}
LOCK=$COMMON/svet-perf.lock
DRY=${SOAK_DRY:-0}
DATE=$(date +%F)
mkdir -p "$LOGS"
LOG=$LOGS/$DATE.log
SUMMARY=$LOGS/summary.txt
commit=-

summary() {
  echo "$DATE $commit exit $1: $2" | tee -a "$SUMMARY"
  exit "$1"
}

# In a dry run, every cargo-side command is printed instead of run.
run() {
  if [ "$DRY" = 1 ]; then echo "dry: $*"; else "$@"; fi
}

capped() {
  run env CARGO_BUILD_JOBS=$JOBS systemd-run --user --scope --quiet \
    -p MemoryMax="$MEM" -p MemorySwapMax=2G -p IOWeight=10 -- "$@"
}

exec > >(tee -a "$LOG") 2>&1
echo "== soak-night $(date -Is) ref $REF tree $TREE"

if [ -e "$TREE/.git" ]; then
  git -C "$TREE" checkout --quiet --detach "$REF" || summary 2 "checkout of $REF in $TREE failed"
else
  git -C "$REPO" worktree add --quiet --detach "$TREE" "$REF" || summary 2 "worktree add at $TREE failed"
fi
commit=$(git -C "$TREE" rev-parse --short HEAD)
echo "== at $commit; load $(cut -d' ' -f1-3 /proc/loadavg)"
cd "$TREE" || summary 2 "no tree at $TREE"

capped scripts/build-guests.sh || summary 3 "build-guests.sh failed"
capped cargo nextest run --workspace --profile soak --run-ignored only --no-run ||
  summary 3 "the soak tier's build failed"

echo "== waiting for the perf lock (at most ${LOCK_WAIT_S} s)"
start=$(date +%s)
run flock -w "$LOCK_WAIT_S" "$LOCK" systemd-run --user --scope --quiet \
  -p MemoryMax="$MEM" -p MemorySwapMax=2G -p IOWeight=10 -- \
  env CARGO_BUILD_JOBS="$JOBS" SVET_REQUIRE_SOFTWARE_ADAPTER=1 \
  cargo nextest run --workspace --profile soak --run-ignored only --no-fail-fast \
  --status-level pass
status=$?
wall=$(( $(date +%s) - start ))
echo "== exit $status after ${wall} s; load $(cut -d' ' -f1-3 /proc/loadavg)"

[ "$DRY" = 1 ] && summary 0 "dry run at $TREE, nothing built or run"
node scripts/test-times.mjs "$LOG" > "$LOGS/$DATE-times.txt" 2>&1
line=$(grep -E '^ *Summary \[' "$LOG" | tail -n 1 | sed -E 's/^ *//')
if [ -z "$line" ]; then
  line="no nextest summary (the perf lock not taken within ${LOCK_WAIT_S} s, or the run died); see $LOG"
fi
summary "$status" "$line"
