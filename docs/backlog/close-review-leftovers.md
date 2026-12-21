# Backlog: Close-review leftovers, by plan

Live, non-blocking technical follow-ups from closed plans that are not yet claimed by open plans (`0084`, `0085`, `0158`). Obsolete pre-audit loaded-reading notes live in [`../backlog-archive.md`](../backlog-archive.md#pre-audit-loaded-reading-close-leftovers-00440126-novdec-2026).

## Plan 0161 (2026-12-21)

- **Red soak test `flythrough::gpu_far_field::the_far_field_follows_the_focus`:** Commit `10bb401d` (Plan 0161 Phase 2) intentionally holds level-1 stand-in quads over unmirrored near chunks (`!near_chunk_mirrored`), so after the focus jump to `EYE + 2560` (where no level-0 near chunks exist), level-1 hits land at `t = 79.92 < SWITCH_1 - 16.0` (`80.0`) and trip line 383's pre-0161 assertion (observed during Plan 0160's area soak; last green in the `2026-12-20` weekly soak before `10bb401d` merged). **Pick up:** update `the_far_field_follows_the_focus` to either populate near chunks at the shifted focus or assert the held level-1 stand-in rule directly on the next `gpu_far_field` touch.

## Plan 0142 (2026-12-15)

- **`far_copies_hold` third `FAR_RULE` downsample check:** Add a third comparison arm in `apps/flythrough/tests/far_field_source.rs` checking `PlantedSource` coarse cells directly against world-downsampled `FAR_RULE` cells within 1 cell so an anchor/rotation bug cannot cancel out across shared helpers. **Pick up:** next edit to `svet-world` plant far copies or [Plan 0159](../plans/done/0159-one-forest-grown-trees-and-foliage-normals.md).

## Plan 0140 (2026-12-13)

- **Entity sun-walk micro-levers (`logs/0140.md`):** (1) skipping `entity_sun_walk` where terrain sun visibility is already `0` (re-evaluate on top of [Plan 0156](../plans/done/0156-unified-3d-sun-walk-and-static-normals.md)'s 3D sun walk); (2) optional low-sun entity shadow ray length cap; (3) first-hit early exit for list-light shadow rays and `sky_shadowed` (`entity_fresh` impact check). **Pick up:** with [Plan 0163](../plans/done/0163-rigs-over-16-parts-and-entity-sockets.md) if entity light-pass cost warrants further cuts beyond per-part AABB culling.

## Plan 0136 (2026-12-13)

- **Uncapped Floor ratio-2 wall-p50 line & `gpu_far_field` `filter` test times:** Record one quiet, uncapped `wall p50 while in view waits` baseline per scene on `main` (replacing 3.30 GHz capped indicative cells), check whether `emission_lands`/`fresh_lands` (`hitrec.wgsl`) can drop from 4 taps to 1 at render-res lighting, and time the four `gpu_far_field` `filter::*` tests uncapped (`< 10 s` or soak-mark).

## Plan 0133 (2026-12-13)

- **Bimodal hills `in view` wait frame count (`353` vs `1254` frames):** Unexplained two-valued drain tail on outdoor hills (`docs/nfr/02-frame-budget.md`); inspect queue tail chunks on the next `BakeQueue` plan.

## Plan 0130 (2026-12-04)

- **`test-changed.mjs` `README.md` `crossReads` blast radius:** `#[doc = include_str!("...README.md")]` and `tests/`/`examples/` file reads currently trigger `rdeps(...)` over almost the entire workspace; narrow doc/test/example file inclusions to `package(...)` only.
- **`check-determinism.mjs` struct-qualified `HashMap` field check:** Qualify `RandomState` map field checks by owning struct name when `check-determinism.mjs` next adds a map rule.

## Plan 0128 (2026-12-04)

- **Gate tests near `10 s` & `TURN_EYE` pose assertion:** Watch `primary_golden_shows_the_carve` (`9.76 s`) and `a_piece_reads_what_the_whole_world_reads` (`9.54 s`) on lavapipe (shrink rig if Mesa updates push over `10 s`), cache `castle` test builds to disk if `quick` ever times out under heavy load, and assert `TURN_EYE` framing invariants in `the_forest_after_a_turn`.

## Plan 0124 & Plan 0115 (2026-12-05, 2026-12-08)

- **LOD-only decoration skip and `--vines` default flip:** Add a `WorldSource` hook letting `Tier::LodOnly` skip `Vined` decoration (`vines` appear on `Full` promotion, `ADR` required) and re-test `--vines` against the switched pre-roll wall-time bar; move `vegetation_floor.png` closer to a clump (`< 100` voxels) on its next re-bless.

## Plan 0121 (2026-12-03)

- **Hills rock-band early-out bottom 7 layers:** Fix `OutdoorSource` rock-band early-out overlap with deep caverns in the lowest 7 layers on the next `outdoor_vector` re-pin ([Plan 0159](../plans/done/0159-one-forest-grown-trees-and-foliage-normals.md)).

## Plan 0120 (2026-12-09)

- **`castle_vector` 1,100-chunk box:** Currently runs in `~8 s` (`< 10 s` bar); narrow to castle tiles only if it ever crosses `10 s`, and ensure `--castle-shot` CLI usage text lists `approach` and `skyline`.

## Plan 0089 (2026-11-30)

- **`svet-dst` M9 extensions:** Byte-level wire `Channel` seam beside `SimNet` (`ADR-0073` Alternative A), `LightStore` schedule oracle reading, `SurfaceMover` crawler in `net` scenario, and a `loom`/`shuttle` pass over `ChunkStore` write-lock / eviction races.
