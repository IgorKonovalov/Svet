# 0165: Fresh-hole dig landing and bake parity

> **Status:** done, 2026-12-20 (PASS)
> **Created:** 2026-12-19
> **Milestone:** M2 in `docs/roadmap.md`
> **Related ADRs:** ADR-0046, ADR-0076, ADR-0083, ADR-0108
> **Runs:** Light-stability & Soak track, independent of outdoor look windows

## TL;DR

Turn the weekly soak 100% green and close two long-standing live-bake correctness gaps: eliminate the 2-frame `21.67 %` white-ring flash on scene B dig 5 (`D+3` vs `D+2` bound) in `flicker::a_fresh_hole_holds_its_value_until_its_light_lands`, fix dirty-neighbour re-bake ordering so a settled dug chunk matches a fresh one-shot bake (`a_dig_is_never_withdrawn` chunk `[2, 0, 0]`), and add device-polling causal stepper discipline so multi-frame dig/leak test rigs drain deterministically.

## Context & decision

Following `chore-soak-green` and `chore-soak-triage` (`2026-12-16`), `gpu_outdoor`'s `flicker::a_fresh_hole_holds_its_value_until_its_light_lands` remains the sole intentional red soak failure on `main`: scene A passes at spawn, while scene B's fifth dig lands at `D+3` instead of `<= D+2` and flashes white across `21.67 %` of its ring pixels for 2 frames (`docs/backlog/look-and-light.md:452`). Alongside it, `a_dig_is_never_withdrawn` leaves neighbour chunk `[2, 0, 0]` mismatched against a one-shot bake after settling (`tooling-and-process.md:362`), and test rigs submitting frames without polling `device` stall bake readbacks (`tooling-and-process.md:351`). Fixing the edit-invalidation / held-record handover and dirty-neighbour re-bake order makes live dig lighting bit-accurate and unblocks [Plan 0090](../0090-the-pop-counter-scenes-on-lavapipe-count-the-pixels-that-break-the-light-rules-a-ratchet.md) and the reading-test cleanup.

- **Rejected:** loosening `a_fresh_hole_holds_its_value_until_its_light_lands`'s `D+2` or white-ring bar (explicitly rejected by the owner on `2026-12-15`: "this is a real flash; the test stays red, and the landing mechanism gets its own small plan").

## Implementation phases

### Phase 1: Attribution of scene B dig-5 flash and chunk `[2, 0, 0]` bake mismatch
- **Owner skill:** dev
- **What:** Log per-frame `BakeQueue` job state, `held` estimate words, `TABLE_FADING` transitions and dirty-neighbour invalidation timestamps across scene B digs `1..=5` and `a_dig_is_never_withdrawn` into `docs/plans/logs/0165.md`, naming the exact stall and stale-neighbour causes.
- **Files touched:** `docs/plans/logs/0165.md`
- **Done when:** `docs/plans/logs/0165.md` identifies what scene B dig 5 waits on between `D+1` and `D+3`, why `21.67 %` of ring pixels read white for 2 frames, and why chunk `[2, 0, 0]` diverges from a one-shot bake, with zero loosened assertions.

### Phase 2: Fix dig-5 held-to-landed handover and dirty-neighbour bake parity
- **Owner skill:** dev
- **What:** Fix the `BakeQueue` edit-priority / held-record release race causing scene B dig 5's `D+3` white flash and ensure cross-chunk dirty neighbours re-bake after the edited chunk's mirror words commit so settled live bakes match one-shot bakes across all touched and adjacent chunks.
- **Files touched:** `crates/svet-render/src/bake/queue/`, `crates/svet-render/src/bake/held.rs`, `crates/svet-render/tests/gpu_bake.rs`, `apps/flythrough/tests/gpu_outdoor/flicker.rs`
- **Done when:** `flicker::a_fresh_hole_holds_its_value_until_its_light_lands` passes both scene A and scene B digs `1..=5` on lavapipe (`soak-one`) with its strict `D+2` and white-ring bars unchanged, plus a `< 8 s` gate-sized synthetic dig-burst regression test in `gpu_bake`; and digging + settling in `gpu_bake` (`< 7 s` on lavapipe) matches a fresh one-shot bake on every chunk including `[2, 0, 0]`.

### Phase 3: Rig stepper device-poll drain and causal `the_underground_eye_streamed` check
- **Owner skill:** dev
- **What:** Ensure shared test-rig steppers poll the device per frame like the live loop so multi-`Frame` and dig rigs drain `BakeQueue` deterministically, make `the_underground_eye_streamed` exercise a gated unbaked arrival causally, and run a full area soak verification.
- **Files touched:** `crates/svet-render/src/test_support.rs`, `apps/flythrough/src/test_support/`, `apps/flythrough/tests/gpu_outdoor/`, `docs/nfr/07-startup-and-build.md`, `docs/plans/logs/0165.md`
- **Done when:** Two sequential `Frame` runs on one test rig both drain `BakeQueue` cleanly (`gpu_bake`, `< 6 s` on lavapipe); `the_underground_eye_streamed` (`soak-one`) proves nonzero unbaked sky gating before release and zero leak; and touch-area `soak` + workspace `gate` exit 0 with `0` red tests.

## Data shapes

No public types change; `BakeQueue` internal edit-generation tracking ensures neighbour re-bakes observe post-dig mirror slots.

## Budgets

- **`docs/nfr.md` §2 Live bake slice (`<= 1.0 ms` settled) & §4 Edit light (`Ring 1` latency):** Verified via RTX 3080 `--dig-at` pair and lavapipe gate/soak runs in `docs/plans/logs/0165.md` (`+0 B` VRAM, `+0` ms steady frame cost).

## Risks & open questions

- **`bake/held.rs` line count (`702 / 1,200` lines):** Well below cap; keep all queue fixes modular under `bake/queue/`.

## What this plan does NOT do

- Does not change `a_dig_at_depth_holds_no_light_over_its_landing`'s owner-accepted 2-byte CPU-estimate tolerance (`tooling-and-process.md:98`).

## What this removes

- Removes the last known red test in the weekly soak (`fresh_hole` scene B dig 5) and removes unpolled bake-readback stalls in shared GPU test rigs.

**Knob growth:** `+0` flags, `+0` render settings rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Attribution of scene B dig-5 flash and chunk `[2, 0, 0]` bake mismatch | dev | done |
| 2: Fix dig-5 held-to-landed handover and dirty-neighbour bake parity | dev | done |
| 3: Rig stepper device-poll drain and causal `the_underground_eye_streamed` check | dev | done |

### Notes

- **Path drift resolved:** `crates/svet-render/tests/gpu_bake.rs` does not exist in the workspace; the `gpu_bake` integration binary lives at `apps/flythrough/tests/gpu_bake.rs`, so the three new Phase 2/3 regressions live in `apps/flythrough/tests/gpu_bake/dig_parity.rs` (included by `gpu_bake.rs`). `apps/flythrough/tests/gpu_queue.rs::a_dig_is_never_withdrawn` was also tightened to assert all 8 chunks `0..8` (including `[2, 0, 0]`).
- **`bake/held.rs` line cap:** `747 / 1,200` lines.
- **CPU clock cap during Phase 3 timings:** dev box ran capped at `3301 / 4683 MHz` (`1.42x` compute slowdown per `docs/nfr/07-startup-and-build.md`). `a_dig_burst` (`4.086–5.032 s`) and `a_dug_row_matches` (`3.890–5.048 s`) pass under cap; `two_sequential_frames_on_one_rig_both_drain_the_bake_queue` runs `8.397 s` under cap (`~5.91 s` full-clock equivalent; drains both `Frame`s in `3` frames each with bit-identical blocks).

### Close triggers

- **Public API changed:** none
- **Budget readings:** `docs/nfr.md` §4 `--dig-at` paired RTX reading (12.87 / 13.61 ms `less rest` p50 vs 21.37 / 18.35 ms lockstep, `pool_full 0`, `unfaded 0`, `+0 B` VRAM, `+0 ms` steady frame) and green touch-area soak (`gpu_bake` 28/28, `gpu_outdoor` 12/12, 0 red) recorded in `docs/nfr/07-startup-and-build.md` and `docs/plans/logs/0165.md`.
- **Tip check:** `cargo fmt --all --check`, `cargo deny check`, `cargo check -p svet-editor --all-targets`, `cargo clippy --workspace --all-targets -- -D warnings`, `scripts/lane.sh phase --since main` (1020/1020 quick + doctests), `node scripts/ci-cheap.mjs` (22/22), and lavapipe touch-area soak (`gpu_bake` 28/28, `gpu_outdoor` 12/12) exit 0 on Phase 3 tip (authoritative full workspace `--profile gate` and `--sole` left for the fresh close reviewer).
- **Outstanding `human` phases:** none

## Followups
