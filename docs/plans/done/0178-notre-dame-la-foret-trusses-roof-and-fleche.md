# 0178: Notre-Dame La Foret trusses, roof and fleche

> **Status:** done 2026-12-27 (verified in fresh Mode 4 review: 686/686 touched + 6/6 sole lavapipe gate, 22/22 ci-cheap, RTX Floor 7.23-8.28 ms / Rich 8.57-10.16 ms <= 16.6 ms, mirror 391-435 MB <= 3.0 GB)
> **Created:** 2026-12-20
> **Milestone:** M7 and M10 in `docs/roadmap.md`
> **Related ADRs:** ADR-0132, ADR-0121, ADR-0128
> **Runs:** after Plan 0177 and Plan 0173

## TL;DR

Crown `apps/notre-dame`'s `5 cm` Gothic stone shell with the lost pre-April-2019 timber and lead superstructure ([ADR-0132](../../adrs/0132-pull-evaluated-5-cm-hybrid-cathedral-source-and-shared-prefabs.md)): generate walkable *"La Forêt"* 13th-century oak roof trusses (`fermes principales` and `secondaires` from the Fromont & Trentesaux pre-fire survey) with its longitudinal inspection catwalk above the `33 m` stone vault extrados, clad the `55 deg` roof in batten-seamed `metallic` weathered lead with ridge cresting and shaft-lit attic lucarnes ([Plan 0173](0173-opaque-metallic-and-ggx-specular-shading.md), [Plan 0155](0155-castle-daylight-glass-haze-shafts-and-interior-light.md)), and raise Viollet-le-Duc's `96 m` 1859 oak-and-lead *flèche* over the crossing (`+0` knobs).

## Context & decision

The defining architectural feature of pre-2019 Notre-Dame is the vertical cut from the `33 m` limestone vault intrados into *"La Forêt"* (`~1,300` medieval oak timbers forming `55 deg` trusses) beneath the metallic lead roof and `96 m` 1859 *flèche*. Per [ADR-0132](../../adrs/0132-pull-evaluated-5-cm-hybrid-cathedral-source-and-shared-prefabs.md), all trusses, lead plates and spire stages evaluate deterministically per chunk in `5 cm` integers (`10–30 cm` = `2–6` voxel timbers, impossible to resolve cleanly at `10 cm`), while `coarse_chunk` preserves the thin `96 m` needle spire across all three clip levels out to `512 m`.

## Implementation phases

### Phase 1: Walkable *"La Forêt"* 13th-century oak trusses and inspection catwalk
- **Owner skill:** dev
- **What:** Generate the pre-fire nave, choir and transept oak carpentry above `z = 660` (`33 m`) in `5 cm` integers—tie-beams, king-posts, rafters, collar beams, Saint-Andrew wind braces, wall plates and longitudinal wooden catwalk with handrails—and add `--shot forest`.
- **Files touched:** `apps/notre-dame/assets/materials.txt`, `apps/notre-dame/src/carpentry.rs`, `apps/notre-dame/src/shots.rs`, `apps/notre-dame/src/lib.rs`, `apps/notre-dame/tests/cpu/carpentry.rs`
- **Done when:** `apps/notre-dame/tests/cpu/carpentry.rs` (`< 3 s`) verifies primary trusses every `~4.0–4.5 m` and secondary trusses at `~0.85 m` spacing in `2–6`-voxel (`10–30 cm`) aged-oak rows without intersecting the stone vault extrados below, and walks a `0.05 m` `CharacterController` `60 m` along the attic catwalk from West nave to crossing with `embedded == false`.

### Phase 2: Batten-seamed `metallic` lead roof, ridge cresting and shaft-lit lucarnes
- **Owner skill:** dev
- **What:** Enclose *"La Forêt"* under `55 deg` batten-seamed weathered-lead roof tables (`Material::metallic` + `roughness` tiers from Plan 0173), ornate lead ridge cresting (`faitage`), parapet gutters and attic dormer lucarnes admitting angled daylight shafts across the oak trusses.
- **Files touched:** `apps/notre-dame/assets/materials.txt`, `apps/notre-dame/src/roof.rs`, `apps/notre-dame/src/carpentry.rs`, `apps/notre-dame/tests/cpu/carpentry.rs`, `apps/flythrough/tests/gpu_notre_dame.rs`
- **Done when:** `carpentry.rs` (`< 3 s`) asserts lead roof rows carry nonzero `metallic` and watertight enclosure everywhere outside dormer apertures; in `gpu_notre_dame` (`< 9 s` on lavapipe), `--shot forest` under a slant afternoon sun renders shadowed light shafts from dormer lucarnes across dark oak rafters while blocking unshadowed sky haze indoors.

### Phase 3: Viollet-le-Duc's 1859 `96 m` crossing *flèche* and far-field spire silhouette
- **Owner skill:** dev
- **What:** Build the crossing radial base framing and two-tier octagonal open-work 1859 *flèche* up to `z = 1,920` (`96 m`: lead-clad oak gables, lancet openings, crockets, finial and gilded rooster) with analytical `coarse_chunk` spire preservation across clip levels `1..3` (`--shot fleche`).
- **Files touched:** `apps/notre-dame/src/fleche.rs`, `apps/notre-dame/src/roof.rs`, `apps/notre-dame/src/shots.rs`, `apps/notre-dame/src/lib.rs`, `apps/notre-dame/tests/cpu/carpentry.rs`, `apps/flythrough/tests/gpu_notre_dame.rs`
- **Done when:** `carpentry.rs` (`< 3 s`) verifies continuous solid spire columns up to `z = 1,920` (`96.0 m`) over the crossing center and unbroken spire presence in `coarse_chunk` at clip levels `1`, `2` and `3` (zero detached floating mip islands); `gpu_notre_dame` (`< 9 s` on lavapipe) asserts nonzero spire silhouette hits from `quai` (`~260 m`, level 3) and `parvis` (`near`).

### Phase 4: Determinism update and `Floor`/`Rich` metallic roof and attic readings
- **Owner skill:** dev
- **What:** Update `apps/notre-dame` determinism hashes for the full roofed cathedral and log RTX 3080 (`Floor`, `Rich` 1080p) frame, specular and chunk-generation timings across `forest`, `fleche` and `skyline` in `docs/plans/logs/0178.md`.
- **Files touched:** `apps/notre-dame/tests/cpu/determinism.rs`, `docs/plans/logs/0178.md`
- **Done when:** `determinism.rs` (`< 3 s`) pins identical 1-thread and 4-thread hashes across carpentry, roof and *flèche* chunks, and `docs/plans/logs/0178.md` records settled GPU frame totals (`<= 16.6 ms` RTX `Floor` and `Rich`) and mirror brick delta (`<= 3.0 GB` VRAM, `ci-cheap.mjs` `22/22`).

### Phase 5: Owner window inside *"La Forêt"* and around the `96 m` *flèche*
- **Owner skill:** human
- **What:** Walk the oak catwalk inside *"La Forêt"* (`--source notre-dame --shot forest`, `F5`) and fly around the lead roof, ridge cresting and `96 m` *flèche* at golden hour (`--shot fleche`, `--shot skyline`) across `Floor` and `Rich`.
- **Files touched:** `docs/plans/logs/0178.md`
- **Done when:** The owner approves the oak truss carpentry, dormer light shafts inside *"La Forêt"*, metallic lead sheen and `96 m` *flèche* silhouette from both close range and distant Seine quays.

### Phase 6: Default `notre-dame` residency (`RESIDENCY_FULL = (32, 34)`), `L1..L3` roof/bake-slot headroom check and refreshed readings
- **Owner skill:** dev
- **What:** Verify `notre-dame` default residency (`RESIDENCY_FULL = (32, 34)` clearing the West Facade from `parvis`, `RESIDENCY_PORTABLE = (16, 24)`), audit unbroken `coarse_chunk` `L1..L3` roof/tower/buttress coverage and settled West Tower `BakeQueue` headroom, and log refreshed RTX 3080 `Floor`/`Rich` readings (while `Plan 0204` caps `r_full = 32` `BakeQueue` RSS `<= 4.0 GB` and scales `JobLoop` slots `16 -> 64`).
- **Files touched:** `apps/flythrough/src/`, `apps/notre-dame/src/`, `apps/notre-dame/tests/`, `apps/flythrough/tests/gpu_notre_dame.rs`, `docs/plans/logs/0178.md`
- **Done when:** Headless CPU/lavapipe tests verify `notre-dame` defaults to `RESIDENCY_FULL = (32, 34)` (`RESIDENCY_PORTABLE = (16, 24)`, `--residency` override preserved), `coarse_chunk` `L1..L3` roof/tower/buttress geometry leaves `0` vertical sky-leak holes across Nave/Crossing/Transepts/Choir/Apse and West Towers, and a settled upper North West Tower `BakeQueue` render reports `pool_full == 0`, `drain_waiting == 0`, `depth == 0`, `jobs == 0` and `0` pitch-black unlit stone pixels (`JobLoop` `16 -> 64` open-slot scaling and `r_full = 32` `BakeQueue` `<= 4.0 GB` RSS cap owned by Plan 0204); RTX 3080 `Floor` & `Rich` 1080p readings hold `<= 16.6 ms` (Phase 4 `r_full = 32` and Phase 6 `r_full = 18` diagnostic), and `ci-cheap.mjs` (`22/22`) exits `0`.

## Data shapes

```rust
// illustrative: apps/notre-dame/src/carpentry.rs (5 cm integer voxel rules)
pub struct TrussFrame {
    pub x_center: i32,
    pub half_span: i32,  // ~130 voxels (6.5 m)
    pub wall_plate_z: i32,
    pub ridge_z: i32,    // ~860 voxels (43.0 m)
    pub primary: bool,   // tie-beam + king-post + collar + braces vs secondary rafter pair
}
```

## Budgets

- **`docs/nfr.md` §2 Frame (`<= 16.6 ms` RTX `Floor` & `Rich` under `ADR-0136`):** Dense `2–6`-voxel attic trusses sit inside an enclosed lead roof (culling sky/far work when indoors and hidden from exterior primary rays), while exterior lead plates shade via `Plan 0173`'s `spec` target. Measured on RTX 3080 Laptop in Phase 4.
- **`docs/nfr.md` §3 Memory & §5 Streaming:** Attic trusses add `~60–90 MB` of `PackedClass::Plane1`/`Plane2` bricks inside `r_full = 32` (`<= 3.0 GB` mirror budget) and early-out via roof-prism AABB checks on non-attic chunks.

## Risks & open questions

- **Sub-pixel aliasing on `15 cm` (`3`-voxel) ridge cresting and *flèche* crockets in motion:** Pair `far_normal` `[2, 6]` with `Plan 0173`'s footprint-widened GGX roughness (`alpha_eff`) on lead cresting rows so sunlit ridge ornaments shimmer neither under FSR 2 pans nor across `switch_t[0]`.
- **Darkness inside *"La Forêt"* away from dormer lucarnes:** Keep authentic dim daytime shaft lighting from the historical lucarnes while testing headlamp (`L`) and dropped inspection lanterns (`1`) along the catwalk in Phase 5.

## What this plan does NOT do

- Does not place the `16` figurative oxidized-copper apostle and evangelist statues around the *flèche* base (stamped as bespoke shared `.vox` prefabs in [Plan 0179](../0179-notre-dame-stained-glass-bespoke-sculptures-and-tour.md) Phase 2).
- Does not add structural burn/collapse scripting of the trusses (engine stays game-agnostic; physics collapse belongs to `ADR-0127` slices).

## What this removes

- Replaces Slice 1's temporary flat extrados weather-cap over the nave/choir/transept vaults with the true *"La Forêt"* attic void, pitched lead roof and crossing *flèche* base.

**Knob growth:** `+0` flags, `+0` render settings rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-27 | owner | 5, 6 | Session 3 window (`live/session3.sh` Run 10): carpentry, lead roof and `96 m` *flèche* approved; added Phase 6 to lower `notre-dame` default `r_full` (`32 -> 18`) eliminating unmirrored nave roof gaps and `bake::Store` table-slot exhaustion on West Towers (while engine-wide streaming `GpuWorld::sync` / `BakeQueue` scaling is drafted in Plan 0204). |
| 2026-12-27 | orchestrator | 6 | Taken on the recommendation, orchestrator, 2026-12-27: test `bake::Store` headroom via `pool_full == 0`, `refused == 0`, `in_view waiting == 0` and `0` pitch-black stone tower squares in `0178` while `JobLoop` `16 -> 64` open-slot dispatch scaling stays in Plan 0204 Phase 3. |
| 2026-12-27 | owner | 6 | Session 4 Run 7: restored `notre_dame::RESIDENCY_FULL` from `(18, 24)` back to `(32, 34)` (`RESIDENCY_PORTABLE` kept at `(16, 24)`) so `switch_t[0]` (`~97.6 m`) clears the West Facade from `parvis` without putting the `L0 -> L1` seam across the belfry louvers; `r_full = 32` `BakeQueue` `<= 4.0 GB` RSS cap and `64`-slot `JobLoop` scaling stay in Plan 0204 while all `L1..L3` zero-gap roof/tower proofs remain intact. |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Walkable *"La Forêt"* 13th-century oak trusses and inspection catwalk | dev | done (same-crate vault extrados cap removal & `SHOT_NAMES`/`determinism` updates; see Notes) |
| 2: Batten-seamed `metallic` lead roof, ridge cresting and shaft-lit lucarnes | dev | done (shared-Frame `gpu_notre_dame` `7.56 s < 9 s` lavapipe; see Notes) |
| 3: Viollet-le-Duc's 1859 `96 m` crossing *flèche* and far-field spire silhouette | dev | done (`carpentry.rs` `0` mip islands L1..3, `gpu_notre_dame` `8.72 s < 9 s` lavapipe; see Notes) |
| 4: Determinism update and `Floor`/`Rich` metallic roof and attic readings | dev | done (`determinism.rs` `1.91 s`, RTX `Floor` `7.23–8.28 ms` / `Rich` `8.57–10.16 ms <= 16.6 ms`, mirror `391–435 MB <= 3.0 GB`) |
| 5: Owner window inside *"La Forêt"* and around the `96 m` *flèche* | human | done (2026-12-27, `live/session3.sh` Run 10; carpentry/roof/fleche approved; `r_full = 32` upload/bake-slot starvation addressed in Phase 6 + Plan 0204) |
| 6: Default `notre-dame` residency tuning (`r_full = 18`), `L1` roof/bake-slot headroom check and refreshed readings | dev | done (`L1..L3` `0` roof/tower holes retained, `gpu_notre_dame` `pool_full == 0`, `in_view waiting == 0`; Session 4 Run 7 restored `RESIDENCY_FULL` to `(32, 34)` so `switch_t[0]` clears the West Facade from `parvis` while Plan 0204 caps `r_full = 32` `BakeQueue` RSS `<= 4.0 GB`) |

### Notes

- **Phase 1 same-crate deviations:** Removed Slice 1's flat `.max(668)` extrados weather-cap in `apps/notre-dame/src/vaults.rs` (plan "What this removes"), wired `carpentry_at` + attic `ZBandMask` in `apps/notre-dame/src/bays.rs`, registered `mod carpentry;` in `apps/notre-dame/tests/cpu.rs`, updated `apps/notre-dame/tests/cpu/masonry.rs` (`SHOT_NAMES.len() >= 7`), and updated interim `apps/notre-dame/tests/cpu/determinism.rs` hashes so Phase 1 passes `lane.sh phase` cleanly ahead of Phase 4's final pin.
- **Phase 2 same-crate deviations:** Exported `roof` + `lead_*` `Rows` in `apps/notre-dame/src/lib.rs`, wired `roof_at` + roof `ZBandMask` in `apps/notre-dame/src/bays.rs`, updated interim `determinism.rs` pins, and reused one `software_device` + `Frame` in `apps/flythrough/tests/gpu_notre_dame.rs` so `parvis`, `nave` and `forest` complete together in `7.563 s < 9 s` on lavapipe.
- **Phase 3 same-crate deviations:** Added `nd-gilt` in `apps/notre-dame/assets/materials.txt`, `FLECHE_TOP_Z = 1920` / `CATHEDRAL_MAX[2] = 1940` in `apps/notre-dame/src/plan.rs`, `TOP_SPAN = 1920` in `apps/notre-dame/src/lib.rs`, and widened `ZBandMask` to `[u64; 4]` (`z = 0..2,048`) + wired `fleche_at` in `apps/notre-dame/src/bays.rs`.
- **Phase 6 Session 4 Run 7 follow-up:** Restored `notre_dame::RESIDENCY_FULL` from `(18, 24)` to `(32, 34)` (`RESIDENCY_PORTABLE` remains `(16, 24)`) because `r_full = 18` placed `switch_t[0]` (`49.6 m`) inside the West Facade belfry louvers from `parvis`, while `Plan 0204` solves `r_full = 32` `BakeQueue` RSS `<= 4.0 GB` and `64`-slot `JobLoop` throughput; all `coarse_chunk` `L1..L3` zero-gap roof/tower fixes and the `193,545`-column test remain intact.

### Close triggers

- **Public API changed:** none in `crates/*` (`apps/notre-dame` adds `carpentry`, `roof`, `fleche`, `nd-oak-*`/`nd-lead-*`/`nd-gilt` material rows and `forest`/`fleche` shots; `apps/flythrough` sets `notre_dame::RESIDENCY_FULL` to `(32, 34)` and `RESIDENCY_PORTABLE` to `(16, 24)`)
- **Budget readings:** RTX 3080 Laptop / Ryzen 9 5900HS, `1920x1080` FSR 2 scale 2, `--settle-far`: at `r_full = 32` (Phase 4) `Floor` `7.23–8.28 ms` / `Rich` `8.57–10.16 ms <= 16.6 ms`, near mirror live VRAM `391.2–435.0 MB <= 3.0 GB` (far clipmap `0.655 GB <= 0.72 GB`); at `r_full = 18, r_lod = 24` (Phase 6) `Floor` `7.45–7.84 ms` / `Rich` `9.12–9.59 ms <= 16.6 ms`, peak RSS `2.08–2.89 GB <= 4.0 GB`, `pool_full == 0`, `refused == 0`, `in_view waiting == 0` (`docs/plans/logs/0178.md`)
- **Tip check:** `scripts/lane.sh tip` exit `0` and `scripts/lane.sh phase gpu_notre_dame` exit `0`
- **Outstanding `human` phases:** none (Phase 5 approved 2026-12-27; Phase 6 `RESIDENCY_FULL = (32, 34)` restored after Session 4 Run 7 and ready for close review)

## Followups
