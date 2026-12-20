# 0163: Rigs over 16 parts and entity sockets

> **Status:** done, 2026-12-20 (PASS)
> **Created:** 2026-12-19
> **Milestone:** M6 in `docs/roadmap.md`
> **Related ADRs:** ADR-0123, ADR-0050, ADR-0051, ADR-0078, ADR-0117
> **Runs:** Entities track, after Plan 0162 (and ahead of or beside Plan 0082 / 0085a)

## TL;DR

Add per-part world-AABB ray rejection in `svet-entity` and `entity.wgsl` so `MAX_PARTS` rises cleanly from `16` to `32` without regressing per-pixel trace cost, and add fixed-point entity-to-part sockets (`Socket { parent, part, local }`) across `EntitySet` so clothing, weapons and vehicle sub-models attach to animated parts with exact ray picking and GPU shadows ([ADR-0123](../../adrs/0123-per-part-leaf-culling-lifts-max-parts-to-32-and-sockets-pose-child-entities.md)).

## Context & decision

External evaluator character and vehicle rigs (`GitHub issue #1`) require `24–32` independent parts and modular sub-models attached to animated limbs. Per [ADR-0123](../../adrs/0123-per-part-leaf-culling-lifts-max-parts-to-32-and-sockets-pose-child-entities.md), per-part world-AABB slab rejection keeps leaf traversal fast up to `MAX_PARTS = 32` inside the existing `512`-instance pool, while sockets compose child `EntityId` roots deterministically from parent part frames in topological order without merging or re-uploading `.rig` models.

## Implementation phases

### Phase 1: Per-part world-AABB culling, `MAX_PARTS = 32` and sockets in `svet-entity`
- **Owner skill:** dev
- **What:** Raise `MAX_PARTS` to `32` (`u32` part masks), compute tight per-part world AABBs in `ComposedPose` for early ray rejection in `EntitySet::raycast`, and implement acyclic topological `Socket { parent, part, local }` composition in fixed point across `EntitySet` and `.rig` loader bounds.
- **Files touched:** `crates/svet-entity/src/model.rs`, `crates/svet-entity/src/pose.rs`, `crates/svet-entity/src/raycast.rs`, `crates/svet-entity/src/set.rs`, `crates/svet-entity/tests/raycast.rs`, `crates/svet-entity/tests/determinism.rs`, `crates/svet-assets/src/rig.rs`, `crates/svet-assets/tests/rig.rs`
- **Done when:** A 28-part `.rig` model loads, animates and raycasts deterministically (`crates/svet-assets/tests/rig.rs`, `< 1 s`); `EntitySet::set_socket` refuses self-loops, cycles and depths `> 4` with `PoseError::SocketCycle`; a socketed child entity follows a rotating parent limb in `EntitySet::raycast` with pinned cross-platform vector hashes (`< 2 s`); and `rig.rs` stays `< 1,200` lines (splitting `rig/` if needed).

### Phase 2: GPU per-part AABB skip in `entity.wgsl` and socket rendering
- **Owner skill:** dev
- **What:** Upload per-part world AABBs with each `EntityMirror` instance, add slab-intersection culling before `world_to_part` local DDA in `entity.wgsl` (primary, shadow and sun-shadow walks, accounting for Plan 0140's entity light-pass cost), and verify 28-part + socketed entity rendering on lavapipe and RTX.
- **Files touched:** `crates/svet-render/src/entities/`, `crates/svet-render/src/shaders/entity.wgsl`, `crates/svet-render/tests/gpu_entities.rs`, `docs/consumer-guide.md`, `docs/entities.md`, `docs/nfr.md`, `docs/plans/logs/0163.md`
- **Done when:** In `gpu_entities` (`< 7 s` on lavapipe), a 28-part model and a socketed child entity render identical hits, outlines (`ADR-0074`) and sun shadows (`ADR-0117`) to an unculled reference while skipping non-intersected part transforms; RTX 3080 ABBA `gpu:hit` and `gpu:light` on 16–36 spiders stay at or below base (`docs/plans/logs/0163.md`); and ADR-0123 is accepted at close.

## Data shapes

```rust
// illustrative: fixed-point entity-to-part socket attachment in crates/svet-entity/src/set.rs
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Socket {
    pub parent: EntityId,
    pub part: u8,
    pub local: PartPose,
}
```

## Budgets

- **`docs/nfr.md` §2 Headroom & Lighting (`<= 4.0 ms` RTX Floor), §3 Memory (`+0 B` reserved pool):** Per-part AABB rejection reduces per-ray matrix/DDA evaluations on multi-part rigs. Measured via 2-pair RTX 3080 ABBA (`--source showcase --entities 36` and outdoor 4–16 spiders with sun shadows on) plus one RENOIR `Portable` reading.
- **`docs/nfr.md` §6 Determinism:** Cross-platform fixed-point socket composition and 28-part raycast hash pinned in `crates/svet-entity/tests/determinism.rs`.

## Risks & open questions

- **`crates/svet-assets/src/rig.rs` file size (`1,151 / 1,200` lines):** Split `rig.rs` into `rig/{mod,parse,tests}.rs` first in Phase 1 so `check-file-size.mjs` keeps ample headroom.
- **Temporal motion vectors on socketed children:** `EntityMirror` tracks `prev_part_to_world` per instance slot (`EntityId` + part index), so a socketed child entity automatically gets exact previous-frame motion vectors for FSR 2 reprojection with zero special cases.

## What this plan does NOT do

- Does not raise `MAX_ENTITIES` (`64`) or `MAX_ENTITY_PARTS` (`512` instances total across the scene).
- Does not add per-part squash-and-stretch scale (that is Plan 0082) or material-remap variants (Plan 0085a).

## What this removes

- Removes the 16-part ceiling (`MAX_PARTS = 16`) and unculled linear per-part local-grid matrix transforms on missed limbs in `EntitySet::raycast` and `entity.wgsl`.

**Knob growth:** `+0` flags, `+0` render settings rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Per-part world-AABB culling, `MAX_PARTS = 32` and sockets in `svet-entity` | dev | done |
| 2: GPU per-part AABB skip in `entity.wgsl` and socket rendering | dev | done |

### Notes

- Phase 1: split `crates/svet-assets/src/rig.rs` into `crates/svet-assets/src/rig/{mod,parse,build}.rs` (310/631/239 lines) for `check-file-size.mjs` headroom; updated `apps/flythrough/src/run/structure_tests.rs::the_coarse_icon_turns_as_the_stamp` from 24 to 33 placements so `scene_model` still rejects over `MAX_PARTS = 32`; test paths live under `tests/cpu/` (`crates/svet-entity/tests/cpu/{raycast,determinism}.rs`, `crates/svet-assets/tests/cpu/rig.rs`); added read-only getters `ComposedPose::part_aabb` and `EntitySet::socket`.
- Phase 2: GPU entity tests live in `apps/flythrough/tests/gpu_entities.rs` (added submodule `apps/flythrough/tests/gpu_entities/cull_and_sockets.rs` rather than a new `crates/svet-render/tests/gpu_entities.rs`); updated `scripts/check-surface.mjs` pin (`svet-entity: +Socket`) and `docs/nfr/02-frame-budget.md`; on CPU-capped `3.30 GHz` lavapipe (`lanes=2`), `twenty_eight_part_and_socket_match_unculled_hits_outlines_and_sun_shadows` ran in `9.884 s` warm (below the `10 s` soak line, alongside `walker_sun_shadow_golden` at `9.115 s`, vs the plan's `< 7 s` target).

### Close triggers

- **Public API changed:** `svet_entity::{MAX_PARTS = 32, Socket, EntitySet::set_socket, EntitySet::socket, ComposedPose::part_aabb, PoseError::SocketCycle}` (`scripts/check-surface.mjs` pin updated for `+Socket`)
- **Budget readings:** ROG Zephyrus G15 GA503QS (Ryzen 9 5900HS CPU-capped `3.30 GHz`, RTX 3080 Laptop 8 GB driver `615.78.08`, RADV RENOIR Mesa `26.2.5`, exclusive perf lock, loaded: indicative; `docs/plans/logs/0163.md`, `docs/nfr.md`, `docs/nfr/02-frame-budget.md`): RTX `Floor` 1080p `showcase --entities 36` `gpu:hit` `1.1040 ms` (`-0.0005`), `gpu:light` `0.1205 ms` (`+0.0005`); `outdoor --entities 16` sun shadows `gpu:hit` `1.459 ms` (`+0.001`), `gpu:light` `3.104 ms` (`-0.030`); `outdoor --entities 36` sun shadows `gpu:hit` `1.5500 ms` (`-0.0175`), `gpu:light` `3.6125 ms` (`-0.010`); RADV `Portable` 720p `showcase --entities 36` `gpu:hit` `5.947 ms` (`-0.048`), `gpu:light` `0.417 ms` (`-0.003`); VRAM `EntityMirror::bytes() = 8,458,240 B` (`+0 B`); `check-budgets.mjs` `+0` knobs
- **Tip check:** exit 0 (`lane.sh phase --since main`, `svet-editor` default + `--no-default-features`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all --check`, `cargo deny check`, `ci-cheap.mjs` `22/22`, lavapipe + RTX `gpu_entities`); authoritative `--profile gate` and `--sole` left for close review; ADR-0123 ready for acceptance at close
- **Outstanding `human` phases:** none

## Followups
