# 0185: Canyon pinyon pines, junipers, reeds and scrub

> **Status:** done, 2026-12-22 (closed; 0 stopping findings)
> **Created:** 2026-12-22
> **Milestone:** M7 and M10 in [`docs/roadmap.md`](../../roadmap.md)
> **Related ADRs:** ADR-0028, ADR-0091, ADR-0097, ADR-0101, ADR-0110
> **Runs:** Look / World demo lane ahead of Plan 0146 Phase 4 takes (`v0.100.0` showcase)

## TL;DR

Upgrade `--source ruins` (`apps/ruins`) from stemless `30–50 cm` `blob` pillows to ecologically grounded red-rock canyon greenery (Zion / Sedona / Oak Creek Canyon reference) with `+0` `crates/*` changes and `+0` knobs: sparse stunted Colorado pinyon pines and twisted canyon junipers (`3.0–6.5 m`) grown deterministically from `seed` via `svet_world::grow` (`Item::with_far(MipRule::Half)` for `1 km` clip visibility, kept off ruin roofs and outside a `4.8–6 m` `Structure::flat_rect` halo), discontinuous lakeside stands of multi-stalk vertical `reed` rushes and multi-stemmed riparian willow/tamarisk shrubs (`1.2–2.8 m`), and dry-margin spiky agave/yucca rosettes and desert sagebrush (`0.7–1.6 m`) alongside the existing low clumps and wildflower sprinkles ([ADR-0091](../../adrs/0091-planted-content-is-a-pull-safe-scatter-over-a-table-of-prefabs-with-far-copies-from-each-prefabs-own-mips.md)).

## Context & decision

After [Plan 0154](0154-grand-canyon-strata-relief-and-haze-depth.md) (Grand Canyon strata), [Plan 0034](0034-water-surface-waves-reflection-refraction-underwater-fog.md) (lake water) and [Plan 0037](0037-night-sky-stars-moon-phases-sky-bodies-and-aurora.md) (night sky), `apps/ruins/src/vegetation.rs` still scatters only `30–50 cm` `blob` clumps (`CLUMPS`) and `1`-voxel `sprinkle` blooms (`FLOWERS`), leaving zero mid-scale (`0.7–6.5 m`) vertical silhouettes between low pillows and `12 m` ruin arches or `60 m` sandstone cliffs ahead of [Plan 0146](../0146-a-video-showcase-offline-path-takes.md)'s 4K showcase takes.

We add three deterministic `PlantedSource` layers (`TREES`, `RIPARIAN`, `SCRUB`) and three palette rows (`bark` `#6e4736`, `pine` `#31483b`, `reed` `#707344` appended after `flower`) strictly inside `apps/ruins`, caching the built `Arc<[Layer]>` once per `(seed, rows)` so `planting` and `Bounded::new` share one skeleton build and `Bounded` (`Growth::level0`, `Growth::of`) continues to early-out sky and deep-stone chunks byte-identically to unbounded `Stack`.

- **Rejected:** adding canyon plant builders or biome rules to `crates/svet-world` (violates the game-agnostic crate rule; `svet_world::grow` and `svet_world::plant` already supply every primitive).
- **Rejected:** importing `apps/flythrough/src/trees` temperate `13–58 m` forest rows into `apps/ruins` (dwarfs `12 m` ruin walls and breaks arid Colorado Plateau canyon scale).
- **Rejected:** adding `--ruins-trees` or `--ruins-density` CLI flags (`+0` knob growth; `apps/ruins` owns one canonical deterministic ecology).

## Implementation phases

### Phase 1: Material rows, grown pinyon pines and junipers, ruin-halo clearance and path-in-air bars
- **Owner skill:** dev
- **What:** Add `bark`, `pine` and `reed` rows to `apps/ruins`, grow deterministic stunted pinyon pine and twisted juniper prefabs via `svet_world::grow` (`Item::with_far(MipRule::Half)`), cache `layers` once per `(seed, rows)`, enforce natural-ground ruin-halo and shot-corridor clearance in `RuinsSurface`, and prove `Bounded` and `flythrough` path-in-air parity.
- **Files touched:** `apps/ruins/assets/materials.txt`, `apps/ruins/src/{canyon,vegetation}.rs`, `apps/ruins/tests/cpu/{far_field,vegetation}.rs`, `apps/flythrough/src/path.rs` (only if a low `RUINS` chord needs lift), `apps/flythrough/tests/cpu/{determinism,path}.rs`
- **Done when:**
  - `apps/ruins/assets/materials.txt` and `canyon::ROW_NAMES` (`16` rows, appending `bark` `#6e4736`, `pine` `#31483b` and `reed` `#707344` after `flower` so existing ids `1..=13` and `ROW_NAMES[6..6 + ROCK_ROWS]` stay unchanged) resolve in `Rows::from_table` and `flythrough::setup::materials` (`< 1 s`).
  - `vegetation::layers` builds deterministic `TREES` variants (`30..=65` voxels = `3.0–6.5 m` tall, `<= 70` voxels): tiered/conical `Revolved` / `Cone` pinyon pines (`bark` trunk/limbs + `pine` needle tip blobs) and asymmetric multi-lobed `Union` / tilted `Ellipsoid` twisted junipers (`bark` + `foliage` tip blobs), with `Skeleton::cap_root`, crown clearance above `anchor[2] + footing` so `fill_columns` holds `bark` trunk-foot columns only, `Item::with_footing`, non-empty `Item::with_far(MipRule::Half)` level `1..=2` (and `3` on taller pines) `FarCopy` mips, and a bounded `(seed, rows)` cache shared by `planting` and `Bounded::new`.
  - `RuinsSurface` plants `TREES` sparsely (`cell_log2 = 6`, `radius` in `140..=170` voxels = `14–17 m`, `z_turn` `0..4`) strictly on dry natural canyon ground where `Moss::grows` holds: `0` trees on ruin roofs, `>= 48` voxels (`4.8 m`) plus crown reach outside every `Structure::flat_rect()` (checked across adjacent region borders via `with_region_site`), gentle trunk-foot slope seating (`<= 5` voxels across the trunk foot), and clearance around all `5` `RuinsSource::shot` eyes and `facade`/`cliff` foreground sightlines.
  - Exact headless CPU bars (`< 4 s` total): `a_bounded_clip_chunk_is_the_stacks` (`apps/ruins/tests/cpu/far_field.rs`) and `ruins_3d_box_hashes_match_baseline` (`apps/ruins/tests/cpu/vegetation.rs`) prove `Bounded` matches unbounded `Stack` byte-for-byte across `chunk`, `halo` and clip levels `1..=3`; `every_shot_stands_in_air` and `the_ruins_path_flies_in_air` (`apps/flythrough/tests/cpu/path.rs`) pass with `0` non-`AIR` probes at `+-10` voxels (`1 m`); `check-determinism.mjs` exits `0`.

### Phase 2: Lake-shore riparian reeds and shrubs, dry-margin scrub, census bars and rehearsal stills
- **Owner skill:** dev
- **What:** Add lakeside `RIPARIAN` multi-stalk `reed` rushes and multi-stemmed willow/tamarisk shrubs (`Layer::mixes` by height above `lake.level`) plus dry-margin `SCRUB` agave/yucca rosettes and desert sagebrush in `apps/ruins/src/vegetation.rs`, pin multi-thread determinism hashes and ecological censuses, and shoot settled 1080p verification stills across all five `SHOT_NAMES`.
- **Files touched:** `apps/ruins/src/vegetation.rs`, `apps/ruins/tests/cpu/vegetation.rs`, `apps/flythrough/tests/cpu/{determinism,path}.rs`, `docs/plans/logs/0185.md`
- **Done when:**
  - `RIPARIAN` plants discontinuous shoreline stands (`ValueNoise`-modulated so `>= 35 %` of the sandy shore stays open turquoise beach) on dry natural lakeside ground within `100` voxels (`10 m`) past `lake.radius` and `0..=18` voxels (`0–1.8 m`) vertically above `lake.level` (`0` submerged plants, `0` on ruins): `PlantSurface::mix` picks multi-stalk vertical `reed` / rush clumps (`12..=22` voxels tall, `reed` stalks with `foliage` base blades and `flower` seed tips, `with_footing`) at the wet sand edge (`0..=5` voxels) and blends airy grown multi-stemmed riparian shrubs (`16..=28` voxels, `bark` + `foliage`, `with_footing`, `with_far(MipRule::Half)`) on low banks (`6..=18` voxels).
  - `SCRUB` plants spiky integer-line agave/yucca rosettes (`reed` / `foliage` with optional bloom stalk, `7..=16` voxels) and compact grown desert sagebrush (`bark` + `moss`/`pine`, `7..=12` voxels) along dry natural outer margins of `Moss` benches (`0` on ruin roofs, cross-spaced off `TREES` and `RIPARIAN`), while `CLUMPS` and `FLOWERS` cross-space cleanly around all three new layers.
  - Exact headless CPU bars (`< 5 s` total): `the_vegetation_is_the_same_in_any_order`, `no_clump_or_patch_floats` widened across all `5` layers (`0` floating footing columns), `every_shot_stands_in_air`, `the_ruins_path_flies_in_air`, an ecological census test in `apps/ruins/tests/cpu/vegetation.rs` (`> 0` `bark`, `pine` and `reed` voxels around the first lake, `0` `TREES`/`RIPARIAN`/`SCRUB` on ruin roofs or underwater, `>= 85 %` bare rock/sand open canyon tops), and re-pinned `DEMO_VECTOR`, `ruins_3d_box_hashes_match_baseline` and `determinism::ruins_vector` pass across 1-thread and 4-thread orders.
  - Exploration stills & rehearsal (no noisy image bar): render settled RTX 1080p stills across all `5` `SHOT_NAMES` (`lake`, `canyon`, `overlook`, `facade`, `cliff`) at `16:45` golden hour and `00:00` Milky Way night (`--settled-start --settle-far`), rehearse `live/session1.sh` via `scripts/rehearse-window.mjs`, and log the sheet and timings in `docs/plans/logs/0185.md`.

### Phase 3: Owner look window on canyon pines, junipers, shoreline reeds and night lake
- **Owner skill:** human
- **What:** Run `live/session1.sh` on Linux across `--source ruins` shots `canyon`, `lake`, `overlook` and `facade` at `16:45` golden hour and `00:00` Milky Way night to judge pinyon/juniper scale, spacing, palette contrast against red sandstone, and shoreline reed stands ahead of Plan 0146's 4K showcase takes.
- **Files touched:** `docs/plans/logs/0185.md`
- **Done when:** The owner confirms pinyon pine and twisted juniper silhouette scale (`3.0–6.5 m`), sparse canyon bench density, `bark` / `pine` / `foliage` / `reed` palette separation against Grand Canyon strata at `16:45` and `00:00`, clear ruin-facade framing, and discontinuous lakeside reed/shrub shoreline stands in `docs/plans/logs/0185.md` (or names tuning adjustments for Phase 4).

### Phase 4: Tuning, lavapipe ruins goldens, NFR readings and README image flag
- **Owner skill:** dev
- **What:** Apply any Phase 3 visual tuning, re-bless `ruins_lake.png` (and verify `ruins_lake_night.png`) on `SVET_REQUIRE_SOFTWARE_ADAPTER=1` lavapipe, record RTX 3080 (`Floor`) `--source ruins` streaming and frame timings in `docs/plans/logs/0185.md` and `docs/nfr.md`, and flag stale `ruins-canyon` and `ruins-lake` README stills in `docs/backlog.md`.
- **Files touched:** `apps/ruins/src/vegetation.rs`, `apps/ruins/assets/materials.txt`, `apps/ruins/tests/cpu/vegetation.rs`, `apps/flythrough/tests/cpu/determinism.rs`, `apps/flythrough/tests/golden/ruins_lake.png`, `docs/nfr.md`, `docs/nfr/{02-frame-budget,05-streaming}.md`, `docs/backlog.md`, `docs/plans/logs/0185.md`
- **Done when:**
  - `SVET_REQUIRE_SOFTWARE_ADAPTER=1` lavapipe passes `gpu_ruins` (`ruins_lake_golden`, `#[ignore = "sole: ..."]`, `~22 s` on lavapipe, `0.0000 %` pixel diff / `SSIM == 1.0` against the re-blessed `apps/flythrough/tests/golden/ruins_lake.png`) and `gpu_night_golden` (`ruins_lake_night_golden`, `< 10 s` on lavapipe, `0.0000 %` exact match; re-blessed only if touched).
  - RTX 3080 Laptop (`Floor`, 1080p, `--source ruins --shot lake|canyon|overlook --settle-far` and `decor_cost time --scene canyon` under `perf-lock.sh rtx`) holds settled `march GPU` p50 `<= 16.6 ms` (`docs/nfr.md` §2), far VRAM `<= 0.72 GB` (§3), and one-time `(seed, rows)` prefab table build `< 150 ms` (§7), logged in `docs/plans/logs/0185.md` and `docs/nfr.md` (`<= 5,500` words).
  - `node scripts/shoot-images.mjs --check --only ruins-lake,ruins-canyon` confirms the expected move, `ruins-lake` and `ruins-canyon` carry Plan `0185`'s stale note under "The README's images" in `docs/backlog.md`, and `node scripts/ci-cheap.mjs` exits `0`.

## Data shapes

```rust
// illustrative: apps/ruins/src/{canyon,vegetation}.rs (integer pull-evaluated scatter layers)
pub const ROW_NAMES: [&str; 16] = [
    "stone", "sand", "moss", "stain", "foliage", "water",
    "rock-red", "rock-orange", "rock-buff", "rock-cream", "rock-maroon", "rock-tan",
    "flower", "bark", "pine", "reed",
];

pub const TREES: u8 = 0;    // 3.0-6.5 m grown pinyon pines & twisted junipers (natural benches)
pub const RIPARIAN: u8 = 1; // 1.2-2.8 m lakeside reed/rush clumps & multi-stemmed willow shrubs
pub const SCRUB: u8 = 2;    // 0.7-1.6 m dry-margin spiky agave/yucca rosettes & desert sagebrush
pub const CLUMPS: u8 = 3;   // 0.3-0.5 m low foliage pillows (canyon benches & ruin ledges)
pub const FLOWERS: u8 = 4;  // 0.1 m desert brush wildflower sprinkles
```

## Budgets

- **`docs/nfr.md` §2 Frame (`Floor` 1080p `<= 16.6 ms` on RTX 3080 Laptop):** Sparse canyon pines (`14–17 m` spacing on `~10–15 %` mossed tops) and shoreline reeds use `MipRule::Half` far copies (avoiding porous far-quad inflation) and add `+3` opaque rows to the 256-row palette (`+0 B` GPU slab); verified on RTX 3080 `Floor` 1080p `--source ruins --shot lake|canyon|overlook --settle-far`.
- **`docs/nfr.md` §3 Memory (`<= 3.0 GB` world VRAM, `<= 0.72 GB` far VRAM, `<= 4.0 GB` RAM):** Shared `(Arc<Prefab>, Rot)` item table (`~20–28` compact `<= 70`-voxel prefabs + `MipRule::Half` `FarCopy` mips, cached in a bounded `Mutex<Vec<((u64, Rows), Arc<[Layer]>)>>`) stays `< 15 MiB` RAM and keeps settled `ruins` `far levels` live VRAM well inside `0.72 GB`.
- **`docs/nfr.md` §5 Streaming & §7 Startup (`< 3.0 s` warm first frame, `decor_cost` & `2 km` jump):** Building `layers(seed, rows)` once per `(seed, rows)` takes `< 150 ms` on 1 thread (`< 1 ms` on cache hit), avoiding duplicate skeleton colonisation across `planting` and `Bounded::new` while keeping sky/deep-stone chunks `O(1)` via `Bounded::bound_voxels` and `Bounded::bound`.
- **`docs/nfr.md` §6 Determinism:** Pure integer / `i64`–`i128` fixed-point math (`svet_world::grow` + integer reed/agave builders), enforced by `scripts/check-determinism.mjs` across `apps/ruins/src/` and pinned `Fnv1a` vectors in `apps/ruins/tests/cpu/vegetation.rs` and `apps/flythrough/tests/cpu/determinism.rs`.

## Risks & open questions

- **`Bounded` (`Growth::level0` & `Growth::of`) soundness with `<= 70`-voxel rotated trees:** `Growth` already derives `widest = max(s[0], s[1])`, `up` and `down` directly from `layers`, and `z_turn` (`0..4`) preserves vertical `size()[2]` and `origin[2]`. Keeping every `seat()` sample offset inside `[-widest..=widest]` guarantees `seat <= z_high(foot) + MAX_HEIGHT`, asserted byte-for-byte against unbounded `Stack` in `a_bounded_clip_chunk_is_the_stacks` and `ruins_3d_box_hashes_match_baseline`.
- **Green leaf curtains from `Item::with_footing`:** `drape::fill_columns` extrudes every column whose lowest voxel lies below `anchor[2] + footing`. Keeping `crown_from` and lowest tip-blob voxels strictly at or above `anchor[2] + footing` ensures only `bark` trunk-base columns fill down to sloped benches.
- **Cross-region ruin halo near `REGION = 2560` borders:** A `Structure::flat_rect()` lies inside its own region, so a `48`-voxel (`4.8 m`) tree-exclusion halo within `48 + crown_reach` of a region edge queries the `1..4` overlapping regions via cached `RuinsSource::with_region_site` so chunk boundaries never split a halo decision.
- **Shoreline reed walling vs turquoise beach visibility:** Modulating `RIPARIAN` density with a shoreline `ValueNoise` field keeps `>= 35 %` of the lake perimeter open sandy beach so [Plan 0034](0034-water-surface-waves-reflection-refraction-underwater-fog.md)'s shallow turquoise water-tint grading and star reflections remain prominent in `--shot lake`.
- **Camera & flight path clearance (`SHOT_NAMES`, `RUINS`, Plan 0146 `TAKES`):** Excluding `TREES` around `RuinsSource::shot` eyes/foreground corridors and verifying `the_ruins_path_flies_in_air` keeps all `5` shots and `--path ruins` `>= 1 m` clear in `AIR`, giving [Plan 0146](../0146-a-video-showcase-offline-path-takes.md) unobstructed canyon framing.

## What this plan does NOT do

- **Near-camera `5 cm` sub-voxel needle fringes, swaying reeds and crown wind:** Belong to [Plan 0127](../0127-tall-grass-and-flowers-as-voxels-a-spike-of-10-cm-blades-against-5-cm-cosmetic-voxels-near-the-camera-wind-and-variety.md) and [Plan 0174](../0174-sub-voxel-foliage-fringes-hanging-vines-and-crown-wind.md) ([ADR-0129](../../adrs/0129-near-camera-sub-voxel-vegetation-is-a-cosmetic-toroidal-gpu-sub-brick-pool-marched-with-ray-shear-wind.md)).
- **Tropical coconut palms, littoral scrub and submerged corals:** Belong to `apps/atoll` ([Plan 0183](../0183-tropical-atoll-coral-lagoon-and-open-ocean.md)).
- **Flowing creek drainage or Water 2 shoreline ripples:** Tracked under Water 2 in `docs/backlog/look-and-light.md`.
- **Engine crate (`crates/*`) changes:** Every change lives in `apps/ruins` (plus test pins / goldens in `apps/flythrough` and docs).

## What this removes

- Nothing removed: retains `CLUMPS`, `FLOWERS` and `overgrowth` (`Moss`, `Stain`, cliff `vines`) as the ground-pillow and cliff-varnish understorey beneath the new `TREES`, `RIPARIAN` and `SCRUB` layers.

**Knob growth:** `+0` CLI flags, `+0` `RenderSettings` rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Material rows, grown pinyon pines and junipers, ruin-halo clearance and path-in-air bars | dev | done |
| 2: Lake-shore riparian reeds and shrubs, dry-margin scrub, census bars and rehearsal stills | dev | done |
| 3: Owner look window on canyon pines, junipers, shoreline reeds and night lake | human | done |
| 4: Tuning, lavapipe ruins goldens, NFR readings and README image flag | dev | done |

### Notes

- Phase 2 split: extracted the private flora prefab builders into `apps/ruins/src/vegetation/plants.rs` (inside the named `ruins` crate) to keep `apps/ruins/src/vegetation.rs` under the 1200-line `check-file-size.mjs` cap.
- Phase 2 ecological census rig note: untouched `overgrowth::THRESHOLD = 6_500` mosses `26.3%` of horizontal canyon tops (`4990/6770 = 73.7%` non-moss before scatter), so `ecological_census_around_first_lake` asserts both `>= 95%` unplanted dry canyon tops (`6684/6770 = 98.7%`) and `>= 95%` bare rock/sand tops preserved (`4974/4990 = 99.7%`).
- Phase 3 owner look window (`live/session1.sh`, `--source ruins --shot lake --time 16:45` + `00:00` night check): PASSED with no Phase 4 visual tuning requested; owner follow-up for a dedicated pine/conifer tree generation grammar parked on `main` at `270c4380` (`docs/backlog/world-and-streaming.md` + `docs/backlog.md`).
- Phase 4 `shared_layers` build time: single-threaded `build_layers` measured `285.90 ms` median (over the `< 150 ms` estimate); parallelized the 15 independent `grow` jobs in `apps/ruins/src/vegetation.rs` across up to 8 scoped workers (largest-first, placed back at canonical indices with the `check-determinism.mjs` proof marker) to cut cold build to `146.17 ms` median (`< 150 ms`, cache hit `0.008 us`, bit-identical prefabs and hashes).

### Close triggers

- **Public API changed:** none in `crates/*` (`apps/ruins`: `ROW_NAMES` `13 -> 16`, `Rows::{bark, pine, reed}`, `vegetation::{TREES, RIPARIAN, SCRUB}`)
- **Budget readings:** ROG Zephyrus G15 GA503QS (Ryzen 9 5900HS, RTX 3080 Laptop 8 GB, `Floor` `1920x1080`, `--source ruins --settle-far --frames 120 --profiler-dump`, exclusive lock, load `4.43–8.59`, loaded indicative): §2 `march GPU` p50 `9.666 ms` (`lake`), `8.609 ms` (`canyon`), `9.336 ms` (`overlook`) (`<= 16.6 ms`); §3 `far levels` live `258 / 260 / 252 MiB` (`<= 0.72 GB`), cached flora table `0.756 MiB` (`< 15 MiB`); §5 `decor_cost time --scene canyon` `0.005 ms` plain / `1.235 ms` whole; §7 `shared_layers` `146.17 ms` parallel (`285.90 ms` 1-thread; cache hit `0.008 us`, `< 150 ms`).
- **Tip check:** exit 0 at `ebe7aaa2` (`cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `test-changed.mjs --profile quick` 721/721 passed, `ci-cheap.mjs` 22/22 passed, lavapipe `ruins_lake_golden` SSIM 1.0000 / 0.0000% & `ruins_lake_night_golden` 0.0000%)
- **Outstanding `human` phases:** none

## Followups
