# 0162: Smooth spider crawl support surface

> **Status:** done, 2026-12-20 (PASS)
> **Created:** 2026-12-19
> **Milestone:** M3 and M6 in `docs/roadmap.md`
> **Related ADRs:** ADR-0050, ADR-0062
> **Runs:** Entities track, independent of look lanes (CPU Phases 1–2 need no GPU lock)

## TL;DR

Eliminate sporadic, stepped spider locomotion across 10 cm terrain terraces by tracing per-tick vs per-frame drawn poses on the outdoor hills, smoothing the kinematic support-plane height and normal transitions inside `svet_sim::SurfaceMover` (in deterministic fixed point) so crawlers glide smoothly up and down voxel steps without dwell-and-snap stalls, and verifying smooth frame-rate-independent `DisplayPose::between` interpolation in a live window.

## Context & decision

In Windows `0133` and `0140` (`--source outdoor --entities 4 --entities-walk on`), spiders moved sporadically across sloped terrain ("we need to ease and smooth the surface that it crawls"). While Plan 0148 Phase 4 fixed 5-degree side-wall hijacks and 90-degree concave-crease normal ping-pong, `SurfaceMover` still steps its body center abruptly across individual 10 cm stair risers and re-orients pitch/roll discretely at step corners. We instrument a headless trajectory smoothness trace first (Phase 1), ease the mover's support height and normal rate-of-change in deterministic integer/fixed-point math while ensuring `DisplayPose::between` interpolates monotonically at arbitrary frame rates (Phase 2), and confirm by eye in one Linux hills window (Phase 3).

- **Rejected:** floating-point spring dampers inside `svet-sim` (`svet-sim` is headless and deterministic across Linux and Windows; all smoothing uses fixed-point integers and Q14 quaternions).
- **Rejected:** visual-only render lag without smoothing `SurfaceMover`'s authoritative trajectory (leaves server raycasts and leg clip phase out of sync with the drawn body, and does not fix tick dwell on voxel risers).

## Implementation phases

### Phase 1: Headless hills crawl trace and jerk attribution
- **Owner skill:** dev
- **What:** Add a deterministic headless trajectory test on sloped hills logging per-tick `SurfaceMover` positions/normals and per-frame `DisplayPose::between` poses (at `50 Hz` and `60 Hz`), quantifying velocity stalls, reversals, angular snaps and clip-phase mismatches in `docs/plans/logs/0162.md`.
- **Files touched:** `crates/svet-sim/tests/surface.rs`, `apps/flythrough/tests/cpu.rs`, `docs/plans/logs/0162.md`
- **Done when:** `docs/plans/logs/0162.md` records the baseline step-size histogram, zero-progress dwell ticks, maximum single-tick angular jump and frame-blend monotonicity on a 300-tick sloped hills walk, isolating the exact share of `SurfaceMover` riser steps vs `DisplayPose` tick pairing (`< 2 s`, zero GPU lock).

### Phase 2: Fixed-point eased support surface and monotonic frame interpolation
- **Owner skill:** dev
- **What:** Smooth `SurfaceMover` support-height and contact-normal transitions across 1–2 voxel terrain risers in deterministic fixed-point math (preserving exact solid non-penetration) and fix any `DisplayPose::between` / leg-clip speed coupling gaps named by Phase 1.
- **Files touched:** `crates/svet-sim/src/surface.rs`, `crates/svet-sim/tests/surface.rs`, `apps/flythrough/src/entities/tick.rs`, `apps/flythrough/src/entities/placed.rs`, `docs/nfr.md`, `docs/nfr/08-collision-and-coarse-grids.md`
- **Done when:** On a 1-in-3 voxel staircase slope (`crates/svet-sim/tests/surface.rs`, `< 2 s`), `SurfaceMover` advances monotonically every tick (`0` dwell/reversal ticks), cuts peak single-tick normal rotation and vertical jerk by `>= 60 %` with zero solid-voxel penetration, pins a cross-platform trajectory hash, and meets `docs/nfr.md` §8 (`<= 20 us` per mover tick).

### Phase 3: Owner window on spiders crawling across hills
- **Owner skill:** human
- **What:** Run one live Linux window (`--source outdoor --time 15:00 --entities 8 --entities-walk on`) watching spiders climb, contour and descend terraced grass slopes at both `60 fps` and uncapped frame rates.
- **Files touched:** `docs/plans/logs/0162.md`
- **Done when:** The owner confirms spider movement across terrain steps reads continuous, organic and smooth without sporadic pauses or snaps.

## Data shapes

```rust
// illustrative: fixed-point smoothed support state on svet_sim::SurfaceMover (1/256 voxel, Q14 normal)
struct SupportEase {
    smooth_normal: [i32; 3],
    riser_offset: i32,
}
```

## Budgets

- **`docs/nfr.md` §8 Surface mover tick (`<= 20 us` single body) & 64-entity locomotion (`<= 1.5 ms` goal):** Measured via `cargo bench -p svet-sim --bench surface` and `--source showcase --entities 64 --entities-walk on --headless` under `perf-lock.sh exclusive`.
- **`docs/nfr.md` §6 Determinism:** Cross-platform integer trajectory hash pinned in `crates/svet-sim/tests/surface.rs`; `check-determinism.mjs` exits 0.

## Risks & open questions

- **Hovering or clipping at true 90-degree cliff drops:** Clamp support easing strictly to step-sized terrace transitions (`<= 2` voxels) so crawling around a true 90-degree wall edge or ledge corner still wraps tightly around the corner without floating in air.

## What this plan does NOT do

- Does not add global A* pathfinding over `WalkableMap` (`docs/backlog/entities.md`, awaits consumer AI needs).

## What this removes

- Removes abrupt single-tick riser height jumps and dwell stalls in `SurfaceMover` slope traversal.

**Knob growth:** `+0` flags, `+0` render settings rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Headless hills crawl trace and jerk attribution | dev | done |
| 2: Fixed-point eased support surface and monotonic frame interpolation | dev | done |
| 3: Owner window on spiders crawling across hills | human | done |

### Notes

- Phase 1 test paths: `crates/svet-sim/tests/cpu/surface.rs` and `apps/flythrough/tests/cpu/wander.rs` (consolidated under `tests/cpu.rs` in both crates rather than standalone `crates/svet-sim/tests/surface.rs` / `apps/flythrough/tests/cpu.rs`).
- Phase 2 pinned course hash updates: `crates/svet-sim/tests/cpu/course.rs` (`0x237e_2b6c_79ea_ce6a`) and `apps/flythrough/tests/cpu/wander.rs` (`0x7671_8431_50f9_6148`) re-blessed for fixed-point support easing. `apps/flythrough/src/entities/placed.rs` required no edits because Phase 1 proved `DisplayPose::between` and `Walkers::refresh_displays` are strictly monotonic on flat terrain; variable-rate monotonicity coverage was added in `apps/flythrough/src/entities/tick.rs`.

### Close triggers

- **Public API changed:** none
- **Budget readings:** `docs/nfr.md` §8 `cargo bench -p svet-sim --bench surface` on AMD Ryzen 9 5900HS (exclusive perf lock, uncapped `4683/4683 MHz`, loaded `2.54 -> 3.03`, commit `b5a45c1f`): `0.662 us` flat floor, `1.104 us` cube edge (`<= 20 us` budget met); 64-spider headless showcase reading remains tracked as an owed uncapped re-read in `docs/nfr.md` §8
- **Tip check:** exit 0 on `8d8fc507` (post-`main` merge): workspace `--profile gate` `2233/2233` passed (`0` over `60 s`, `1560.2s`), `-p svet-editor --profile gate` (`16/16`), `--sole --since main` (`7/7`), `--workspace --no-default-features`, doctests (`workspace` + `svet-world`), `clippy`, `fmt`, `deny`, `check-determinism.mjs`, `check-budgets.mjs` (`+0` knobs), `ci-cheap.mjs` (`22/22`)
- **Outstanding `human` phases:** none (Phase 3 PASS on 2026-12-20, `live/session0162.log`)

## Followups

- Reshoot / add an outdoor smooth-crawling spider shot for the README in [Plan 0157](../0157-readme-redesign-and-post-polish-still-refresh.md) (owner note, Phase 3 window 2026-12-20).
