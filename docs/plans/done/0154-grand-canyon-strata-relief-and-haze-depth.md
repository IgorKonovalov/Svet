# 0154: Grand Canyon strata, relief and haze depth

> **Status:** done, 2026-12-20
> **Created:** 2026-12-19
> **Milestone:** M9 in `docs/roadmap.md`
> **Related ADRs:** ADR-0030, ADR-0073, ADR-0110
> **Runs:** Phases 1–2 run in parallel with Plan 0153 (CPU-only); Phases 3–5 run on the GPU lock after Plan 0153 merges

## TL;DR

Reshape `--source ruins` around the **Grand Canyon (USA)** as visual reference: alternating massive cliff-forming sandstone/limestone units and thin-bedded red shale/siltstone slope-formers in `apps/terrain` and `apps/ruins`, subtle integer stratigraphic dip and talus scree on soft benches, a natural warm iron-oxide red/terracotta/buff/cream rock palette in `apps/ruins/assets/materials.txt`, and a calibrated default aerial haze peak (`HAZE_PEAK` via existing `--aerial N`) so 1 km canyon walls keep warm depth and shadow drama instead of grey fog. Phases 1–2 are 100% headless integer CPU work and run in parallel with Plan 0153; Phases 3–5 run on the GPU lock after Plan 0153 merges for one `<= 3`-arm owner look window and `ruins-*.webp` refresh.

## Context & decision

At Plan 0123's canyon window (2026-12-05) and the 2026-12-18 spin on `--source ruins`, the carved canyon read softer and less red than nature, and distance haze (`apps/flythrough/src/hud/media.rs` `HAZE_PEAK = 300.0`, originally `1000.0`) washed distant canyon walls toward grey early. Live code inspection shows why:
1. `Beds::draw` (`apps/terrain/src/basin.rs:80-95, 137-200`) picks `12..=16` alternating hard (`40..=250` voxels) and soft (`30..=150` voxels) beds with uniform random row assignment across `ROCK_ROWS = 6`, and `Canyon::rock` (`apps/ruins/src/canyon.rs:422-427`) indexes `beds().at(z)` by flat world `z` alone, turning a 25 m bed into one uniform band with no sub-lamination, gentle regional dip or talus scree apron on soft slopes.
2. `apps/ruins/assets/materials.txt` places its six `rock-*` rows (`#a5573a`, `#c27d4e`, `#d4ae85`, `#e2cdb0`, `#7d4030`, `#a98468`) in a muted tan-brown range rather than the Grand Canyon's distinct stratigraphic contrasts (bright Kaibab/Coconino cream-buff caprock, Redwall/Supai vermilion-terracotta cliffs, deep Hermit maroon-red shales, warm talus sand/scree).
3. `flythrough` already supports `--aerial N` (`apps/flythrough/src/cli/outdoor.rs:38`), so comparing `HAZE_PEAK` arms (`300`, `120`, `50`) needs zero new flags or render settings.

We keep all terrain rules strictly in `apps/terrain` and `apps/ruins` (preserving `crates/svet-world`'s game-agnostic boundary and `scripts/check-determinism.mjs`'s integer-only enforcement, which already covers `apps/terrain/` and `apps/ruins/`). Phases 1 and 2 build and unit-test the Grand Canyon stratigraphic column, cliff/bench terrace profile, sub-bed lamination / gentle integer dip, talus scree rule, and warm rock palette on CPU without touching the GPU lock. Once Plan 0153 merges its far-cliff shadow and sky fixes, Phase 3 shoots sun-angle rehearsal sheets across `overlook`, `canyon`, `cliff` and `lake` for `<= 3` haze/palette arms, Phase 4 (`human`) picks the look in a live Linux window, and Phase 5 locks `HAZE_PEAK` and refreshes `ruins-canyon.webp` and `ruins-lake.webp`.

- **Rejected:** adding canyon strata or biome rules to `crates/svet-world` (violates the game-agnostic crate rule; `apps/terrain` and `apps/ruins` own demo geology).
- **Rejected:** adding floating-point noise or non-local thread state to `Canyon::rock` (`check-determinism.mjs` enforces integer-only math across `apps/terrain/src` and `apps/ruins/src`).

## Implementation phases

### Phase 1: Grand Canyon stratigraphic beds, stepped cliff-bench relief and talus
- **Owner skill:** dev
- **What:** Refine `apps/terrain/src/basin.rs` and `apps/ruins/src/canyon.rs` in pure integer math so hard cliff-formers (massive caprock and redwall cliffs) and soft slope-formers (recessed shale benches with talus aprons) carve sharper Grand Canyon stepped profiles (`Beds::sharpen`, `CARVED_DEPTH`, cliff/bench ratios) while preserving tightly bounded `Canyon::band` and `rock_floor` envelopes.
- **Files touched:** `apps/terrain/src/basin.rs`, `apps/terrain/tests/cpu.rs`, `apps/ruins/src/canyon.rs`, `apps/ruins/tests/cpu.rs`
- **Done when:** `Beds::sharpen` remains monotone and bounded within each bed's top so `Canyon::band` encloses every sampled `Column::surface()` across a 4,096-column grid (`apps/ruins` CPU test); `Basin` build time and `RuinsSource::fill` / `fill_clip` stay deterministic across thread orders; and `node scripts/check-determinism.mjs` + `cargo nextest run -p terrain -p ruins --profile quick` exit 0 (zero GPU lock).

### Phase 2: Stratigraphic sub-lamination, gentle dip and Grand Canyon rock palette
- **Owner skill:** dev
- **What:** Add subtle integer stratigraphic dip, thin-bed shale/sandstone sub-lamination and soft-slope talus scree material selection in `apps/ruins/src/canyon.rs` and `lib.rs`, and tune `apps/ruins/assets/materials.txt` (`rock-*`, `stone`, `sand`) to Grand Canyon reference strata (Coconino/Kaibab cream-buff, Redwall/Supai terracotta-red, Hermit deep maroon, warm desert talus) verified via `apps/ruins/src/preview.rs` slice renders.
- **Files touched:** `apps/ruins/src/canyon.rs`, `apps/ruins/src/lib.rs`, `apps/ruins/src/preview.rs`, `apps/ruins/assets/materials.txt`, `apps/ruins/tests/cpu.rs`, `apps/flythrough/tests/cpu.rs`
- **Done when:** Full-detail `WorldSource::fill` and coarse `fill_clip` agree on bed materials across clip levels (`apps/ruins` CPU test), cross-seed determinism hashes are pinned in `apps/ruins/tests/cpu.rs` and `apps/flythrough/tests/cpu.rs`, slice previews write clean PNGs in `< 2 s` without GPU, and `node scripts/ci-cheap.mjs` exits 0 (zero GPU lock).

### Phase 3: Post-0153 canyon sun-angle and `--aerial` haze rehearsal sheets
- **Owner skill:** dev
- **What:** After Plan 0153 merges, render settled headless contact sheets (`overlook`, `canyon`, `cliff`, `lake` at `08:00`, `10:00`, `16:30` and `17:15` low-sun alpenglow) comparing three `--aerial` haze peaks (`300`, `120`, `50`) over the new Grand Canyon strata against the owner's 4 reference photos in `~/Work/svet-live-archive/owner-stills/plan-0154/ref-grand-canyon-{1..4}*.jpg` and checking the 1 km far-field horizon fade, logging fill and frame timings in `docs/plans/logs/0154.md`.
- **Files touched:** `docs/plans/logs/0154.md`
- **Done when:** Contact sheets for all three `--aerial` arms (`300`, `120`, `50`) across the four shots and four sun hours (`08:00`, `10:00`, `16:30`, `17:15`) are rendered under `perf-lock.sh rtx`, inspected for blown/black/hole artifacts and 1 km far-limit hard-edge visibility at `overlook` (plus compared against the archived Grand Canyon references), and logged with `Ruins` generation/frame timings in `docs/plans/logs/0154.md` (exploration phase: every arm goes to the Phase 4 window).

### Phase 4: Owner look window on Grand Canyon strata and haze peak
- **Owner skill:** human
- **What:** Inspect the Phase 3 contact sheets and fly `--source ruins` (`overlook`, `canyon`, `cliff`, `lake`, cycling time of day and `--aerial 300|120|50`) in a live Linux window to pick the rock palette/strata tuning, default `HAZE_PEAK`, and whether the 1 km far limit needs an end-haze ramp.
- **Files touched:** `docs/plans/logs/0154.md`
- **Done when:** The owner picks the final strata/palette adjustments (if any), the default `HAZE_PEAK` value, and any 1 km far-limit haze fade in `docs/plans/logs/0154.md` (2026-12-19, `live/session0154.log`: picked global `HAZE_PEAK = 50` keeping `--aerial N` configurable, 1 km far-limit edge fine as-is, and requested Phase 4b to align strata/turf/cliff rock with `ref-grand-canyon-{1..4}`).

### Phase 4b: Grand Canyon reference fixes — sheer-cliff `rock_floor`, arid scrub and clean canyon floor
- **Owner skill:** dev
- **What:** Fix the three visual gaps surfaced by Phase 3–4 against `~/Work/svet-live-archive/owner-stills/plan-0154/ref-grand-canyon-{1..4}*.jpg` purely inside `apps/ruins` (integer deterministic): (1) extend stratified `Canyon::rock` down sheer cliffs instead of cutting off to uniform grey `stone` `48` voxels below `dry_band.0` (`overlook` foreground cliff), (2) dial bright lush `turf`/hanging `vine` coverage back to sparse dark olive-sage arid desert scrub on rim terraces and talus seams so `85–95 %` of the canyon is exposed rock, and (3) cover flat canyon-floor benches in cohesive warm desert sand/talus wash (eliminating `dip_z` floor checkerboards) while warming `rock-cream` slightly so sunlit caprock doesn't clip chalk-white. Re-render a settled `--aerial 50` comparison sheet (`overlook`, `canyon`, `cliff`, `lake` at `08:00`, `10:00`, `16:30`, `17:15`) for quick visual sign-off before Phase 5.
- **Files touched:** `apps/ruins/src/canyon.rs`, `apps/ruins/src/vegetation.rs`, `apps/ruins/src/lib.rs`, `apps/ruins/assets/materials.txt`, `apps/ruins/tests/cpu.rs`, `apps/ruins/tests/cpu/vegetation.rs`, `apps/flythrough/tests/cpu.rs`, `docs/plans/logs/0154.md`
- **Done when:** Sheer foreground cliffs (`overlook`) show continuous strata all the way down (zero blocky `stone` tile steps), canyon rock dominates (`>= 85 %` exposed rock with sparse muted desert scrub), flat canyon floor shows cohesive sand/talus wash (no `dip_z` patch checkerboard), `full` vs `coarse_chunk` agreement & determinism hashes pass (`check-determinism.mjs` exit 0, CPU throughput within `5 %`), and the `--aerial 50` `4x4` RTX sheet is visually verified against `ref-grand-canyon-{1..4}` and shown to the owner before Phase 5.

### Phase 5: Lock `HAZE_PEAK = 50`, re-bless ruins goldens and record NFR readings
- **Owner skill:** dev
- **What:** Set `apps/flythrough/src/hud/media.rs::HAZE_PEAK` to `50.0` (keeping `--aerial N` and API configurable, updating CLI/HUD unit tests), guard `outdoor_styles` off `--source ruins` in `run/tables.rs`, re-bless affected `ruins` / outdoor / aerial lavapipe goldens, refresh `ruins-canyon.webp` and `ruins-lake.webp` (plus any moved `shots.json` images if needed; full README redesign stays in Plan 0157), and record NFR §5/§2 readings.
- **Files touched:** `apps/flythrough/src/hud/media.rs`, `apps/flythrough/src/run/tables.rs`, `apps/flythrough/src/cli/tests/outdoor.rs`, `apps/flythrough/tests/goldens/`, `docs/images/`, `docs/flythrough.md`, `docs/nfr.md`, `docs/plans/logs/0154.md`, `docs/backlog/world-and-streaming.md`, `docs/backlog/look-and-light.md`, `docs/backlog.md`
- **Done when:** `run/tables.rs` applies `outdoor_styles` only to outdoor hills scenes (not `--source ruins`); `HAZE_PEAK == 50.0` with `--aerial N` override verified; lavapipe workspace gate (`SVET_REQUIRE_SOFTWARE_ADAPTER=1`) and `gpu_far_field` ruins tests pass; `Ruins` chunk generation throughput and RTX Floor ruins frame timings are recorded in `docs/plans/logs/0154.md` and `docs/nfr.md` (`<= 5,500` words); and `ci-cheap.mjs` exits 0.

## Data shapes

```rust
// illustrative: integer stratigraphic dip + sub-bed lamination in apps/ruins/src/canyon.rs
// All math is deterministic i32/i64 (zero floats, zero unseeded state).
let dip_z = z + ((x * DIP_X + y * DIP_Y) >> DIP_SHIFT);
let bed = self.basin().beds().at(dip_z);
```

## Budgets

- **`docs/nfr.md` §5 Streaming & generation throughput:** Sub-lamination and dip add `<= 5` integer ops per rock voxel inside the `ROCK_SKIN` band (deep rock below `rock_floor` and air above `band.1` still early-out at chunk/clip level from Plan 0150); `RuinsSource::fill` and `fill_clip` must stay within `5 %` of pre-plan throughput (`cargo bench` / `--source ruins --settle-far` loading stage times in `docs/plans/logs/0154.md`).
- **`docs/nfr.md` §2 Frame time & §3 Memory:** `+0 B` VRAM and `0.0 ms` shader cost (`HAZE_PEAK` is an existing uniform scalar; `materials.txt` keeps the existing row count or stays well inside the 256-row palette).
- **`docs/nfr.md` §6 Determinism:** Cross-platform `Fnv1a` chunk and clip-chunk hashes pinned in `apps/ruins/tests/cpu.rs`; `node scripts/check-determinism.mjs` exits 0.

## Risks & open questions

- **`Canyon::band` soundness if dip shifts heights:** Keep stratigraphic dip strictly in **material selection** (`Canyon::rock(dip_z)`), or widen `dry_band` by the exact dip/sharpen bound, so `Canyon::band` never under-approximates `Column::surface()` (asserted across exhaustive 2D grid bounds in Phase 1).
- **Changing global `HAZE_PEAK` moves non-ruins outdoor goldens:** If the owner picks a lower global `HAZE_PEAK` (e.g. `120` instead of `300`), `woods-dawn.webp`, `banner.webp` and `gpu_aerial`/`gpu_outdoor_golden` move too; Phase 4 explicitly asks whether the picked `HAZE_PEAK` is global across outdoor scenes (recommended, matching `look-and-light.md`'s hills + canyon note) and Phase 5 re-shoots/re-blesses any moved image.

## What this plan does NOT do

- Does not add river drainage physics or analytic water waves/reflections on the ruins lake (that is `Plan 0034` redrafted, Water 1).
- Does not build humidity-driven time-of-day fog or local valley-fog media volumes (`docs/backlog/look-and-light.md`, after clouds).
- Does not build the 1.5 km mountain source (`docs/backlog/world-and-streaming.md`, Mountains plan).

## What this removes

- Replaces the interim muted `rock-*` hex values accepted as placeholders in Plan 0114 (2026-12-08) and the un-laminated flat-`z` bed lookup in `Canyon::rock`.

**Knob growth:** `+0` flags, `+0` render settings rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields (`--aerial N` already exists).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-19 | architect | 3–5 | Fold 1 km far-field horizon haze-fade check at `overlook` and guard `outdoor_styles` off `--source ruins` (`run/tables.rs`, owner backlog sweep). |
| 2026-12-19 | orchestrator (owner) | 3 | Added `17:15` low-sun alpenglow hour to Phase 3 contact sheets and linked the owner's 4 Grand Canyon reference photos (`~/Work/svet-live-archive/owner-stills/plan-0154/ref-grand-canyon-{1..4}*.jpg`). |
| 2026-12-19 | orchestrator (owner) | 4 / 4b / 5 | Recorded Phase 4 window verdict (`HAZE_PEAK = 50`, 1 km rim edge fine as-is) and added Phase 4b for the three Grand Canyon reference fixes (`rock_floor` sheer-cliff cutoff, arid desert scrub vs lush green turf/vines, cohesive canyon-floor wash + warmer caprock). |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Grand Canyon stratigraphic beds, stepped cliff-bench relief and talus | dev | done |
| 2: Stratigraphic sub-lamination, gentle dip and Grand Canyon rock palette | dev | done |
| 3: Post-0153 canyon sun-angle and `--aerial` haze rehearsal sheets | dev | done |
| 4: Owner look window on Grand Canyon strata and haze peak | human | done |
| 4b: Grand Canyon reference fixes — sheer-cliff `rock_floor`, arid scrub and clean canyon floor | dev | done |
| 5: Lock `HAZE_PEAK = 50`, re-bless ruins goldens and record NFR readings | dev | done |

### Notes

- Phase 1: shifted `apps/ruins/tests/cpu/vegetation.rs::EXTENT` z-range from `-6..-4` to `-10..-8` (same 4x4x2 volume) so `no_clump_or_patch_floats` and `every_vine_hangs_from_a_lip` cover the recessed bench and lower cliff wall where both clumps and flower patches land; re-pinned `ruins.rs` and `vegetation.rs` hashes alongside `canyon.rs` and `basin.rs`.
- Phase 2: touched `apps/ruins/src/sites.rs` (in `apps/ruins`) to add `talus: false` on flattened ruin columns and `Site::column_in_basin` to avoid per-column basin TLS lookups in `RuinsSource::chunk`/`far_columns`.
- Phase 3: rendered 48 settled RTX stills (`4` shots x `4` hours x `--aerial 300|120|50`, `0` NaN/black/blown/hole artifacts), RTX `Floor` `1920x1080` profiler readings (`canyon` `march GPU p50 5.500 ms`, `overlook` `5.454 ms` at `1740 MHz P0`), and rehearsed `live/session0154.sh` (`3/3` ok, `0` loud). Flagged for Phase 4 owner judgment: bright green `turf`/`vine` coverage vs arid Grand Canyon references, `Canyon::rock_floor` 64-voxel tile grey `stone` cutoff on `overlook`'s right foreground cliff, and hard 1 km far-limit edge at `10:00` across all three `--aerial` arms.
- Phase 4b: edited `apps/ruins/src/overgrowth.rs` (within `apps/ruins`, where `THRESHOLD`/`TUFT_ODDS`/`VINE_ODDS` live; plan named `vegetation.rs`), shifted `apps/ruins/tests/cpu/overgrowth.rs::EXTENT` z-range from `-6..-4` to `-10..-8` (same 4x4x2 basin-floor volume as `vegetation.rs::EXTENT`) so `the_sites_change_no_tuft_or_vine` anchors tufts under sparse arid scrub, and re-pinned determinism hashes in `apps/ruins/tests/cpu/` and `apps/flythrough/tests/cpu/determinism.rs`. Verified 19 settled `--aerial 50` RTX stills (`live/p4b-sheets/sheet-p4b-aerial50.png` + 3 `1080p` hero candidates in `live/p4b-sheets/heroes/`, `0/19` flagged).
- Phase 5: passed `RunMode` into `run::tables::set_sky_and_styles` via `styles_for(mode, leaf_shadow)` (touching callers `apps/flythrough/src/run/{frame_prepare,far,loading/pre_roll}.rs`), updated `--aerial` help/menu text in `cli/outdoor.rs` and `tests/cpu/menu.rs`, re-blessed `media_dawn.png` and `ruins_lake.png` on lavapipe (unblessed pass), switched `ruins-lake` in `docs/images/shots.json` from obsolete `--pre-roll-stepped` (which hung past 300 s in infinite coarse pre-roll) to `--settled-start --settle-far --frames 1200`, and refreshed all 6 Plan 0154-affected outdoor/ruins `docs/images/*.webp` (`banner`, `woods-dawn`, `castle`, `castle-skyline`, `ruins-lake`, `ruins-canyon`; all 6 pass `--check`; 5 unrelated pre-existing drifted non-outdoor shots left for Plan 0157).

### Close triggers

- **Public API changed:** `apps/terrain::Beds`, `apps/ruins::canyon` / `overgrowth`, `apps/flythrough::hud::HAZE_PEAK` (`300.0 -> 50.0`); `+0` `crates/*` public API changes
- **Budget readings:** RTX 3080 Laptop (`docs/nfr.md` §2 & §5, `docs/nfr/02-frame-budget.md`, `docs/nfr/05-streaming.md`, `docs/plans/logs/0154.md`): `decor_cost time --scene canyon` `whole median 1.707 ms` (`-1.7%` vs Plan 0150); Floor `1920x1080` ruins `march GPU p50 5.331 ms` (`canyon`) / `5.117 ms` (`overlook`), far live quads `-13.0%` to `-13.6%` (`CPU-capped 3.30 GHz: loaded, indicative`)
- **Tip check:** `tip check exit 0 at d283ddf2` (`scripts/lane.sh phase --since main`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo fmt --all --check`, `cargo deny check`, `node scripts/ci-cheap.mjs` 22/22, affected lavapipe GPU tests + `ruins_lake_golden` unblessed pass)
- **Outstanding `human` phases:** none (Phase 4 verdict recorded 2026-12-19; owner authorized Phase 4b -> Phase 5 overnight)

## Followups

- **README gallery & hero selection ([Plan 0157](../0157-readme-redesign-and-post-polish-still-refresh.md)):** `1080p` Phase 4b hero candidates (`hero_overlook_1715.png`, `hero_canyon_1630.png`, `hero_lake_1000.png`) and the 5 unrelated non-outdoor `docs/images/*.webp` shots (`dig`, `spider-walk`, `walker-walk`, `castle-candles`, `hud`) wait for Plan 0157's post-polish README redesign.
- **Humidity-driven `HAZE_PEAK` ([Plan 0036](../0036-weather-rain-snow-wind-wet-surfaces-snow-cover-lightning.md)):** `--aerial N` and `Media::haze_peak` stay configurable (`HAZE_PEAK = 50.0` default) so Weather can modulate haze density with humidity/clouds.
- **Window `0154` findings:** first-move startup stagger (`docs/backlog/performance-and-frame.md`), sheer-cliff `switch_t[0]` shadow band (`Plan 0156`), and black sky with live aerial glow after `1 off profile` (`docs/backlog/look-and-light.md`).
