# 0179: Notre-Dame stained glass, bespoke sculptures and tour

> **Status:** done 2026-12-28 (CC0 rose/lancet stained glass, shared .vox sculptures, 1850 K candlelit night, daytime vault bounce and --path notre-dame)
> **Created:** 2026-12-20
> **Milestone:** M6, M7 and M10 in `docs/roadmap.md`
> **Related ADRs:** ADR-0132, ADR-0131, ADR-0141, ADR-0121, ADR-0125, ADR-0128
> **Runs:** after Plans 0177, 0178, 0199 and 0200 (closed)

## TL;DR

Complete the pre-April-2019 `5 cm` Notre-Dame flagship showcase ([ADR-0132](../../adrs/0132-pull-evaluated-5-cm-hybrid-cathedral-source-and-shared-prefabs.md)): project rectified public-domain/CC0 orthophotos of the `12.9 m` West, North and South Rose Windows and *grisaille*/coloured lancets into a `192`-row `TRANSLUCENT` stained-glass palette (`PackedClass::Wide` bricks casting both direct RGB sun beams and [ADR-0131](../../adrs/0131-metric-translucent-optical-density-and-baked-chromatic-sky-tint.md) sunless North Rose cobalt sky bleed), stamp compact in-repo `.vox` sculptures and liturgical furnishings via [Plan 0160](0160-stamped-castle-far-field-and-shared-prefabs.md) shared `(Arc<Prefab>, Rot)` placements, plant grown Île de la Cité trees, and ship `--path notre-dame` (`+0` knobs).

## Context & decision

Slices 1–2 ([Plans 0177](0177-notre-dame-5-cm-site-and-gothic-masonry.md)–[0178](0178-notre-dame-la-foret-trusses-roof-and-fleche.md)) establish the `5 cm` Gothic stone shell, *"La Forêt"* trusses (`carpentry.rs`), lead roof (`roof.rs`) and `96 m` *flèche* (`fleche.rs`) at `RESIDENCY_FULL = (32, 34)`. Slice 3 adds the two remaining hybrid layers from [ADR-0132](../../adrs/0132-pull-evaluated-5-cm-hybrid-cathedral-source-and-shared-prefabs.md)—CC0/public-domain orthophoto-projected `TRANSLUCENT` stained glass (`PackedClass::Wide` over `Plan 0170`'s `4,096`-row material capacity) and compact bespoke `.vox` sculptures/furnishings (`< 5 MiB` total)—plus grown park trees reusing `apps/flora` ([ADR-0141](../../adrs/0141-shared-flora-recipe-crate-habit-transforms-and-protocol-driven-specimens-inspector.md), [Plan 0199](0199-tree-habits-broadleaf-scaffolds-and-specimens-inspector.md)), deterministic `--path notre-dame` benchmarks/takes, and lavapipe goldens.

## Implementation phases

### Phase 1: Public-domain/CC0 rose and lancet stained-glass projection (`192` `TRANSLUCENT` rows)
- **Owner skill:** dev
- **What:** Commit compact RLE stained-glass colour maps (`< 128 KiB`) and `assets/SOURCES.md` (`CC0`/public-domain provenance) for the West, North and South Roses plus choir/nave lancets, mapping `192` `MaterialFlags::TRANSLUCENT` rows (`PackedClass::Wide`) behind Slice 1's stone bar tracery and dark lead cames (`--shot north-rose|south-rose`).
- **Files touched:** `apps/notre-dame/assets/SOURCES.md`, `apps/notre-dame/assets/glass/`, `apps/notre-dame/assets/materials.txt`, `apps/notre-dame/src/{glass,lib,shots,tracery}.rs`, `apps/notre-dame/tests/cpu/glass.rs`, `apps/flythrough/src/notre_dame.rs`, `apps/flythrough/tests/gpu_notre_dame.rs`
- **Done when:** `apps/notre-dame/tests/cpu/glass.rs` (`< 2 s`) verifies `<= 256` total scene materials (`<= MAX_MATERIALS`), `PackedClass::Wide` brick packing on multi-hue rose panes, and zero opaque emitter flags on glass rows; in `gpu_notre_dame` (`< 9 s` on lavapipe), noon south sun through `south-rose` projects multi-hue RGB patches (`R > 2.0 * B` on ruby petals, `B > 2.0 * R` on sapphire medallions) while sunless `north-rose` bakes `B > 1.8 * R` cobalt sky bleed onto north-transept stone reveals.

### Phase 2: Bespoke in-repo `.vox` sculptures, copper apostles and candlelit furnishings
- **Owner skill:** dev
- **What:** Author and stamp compact in-repo `.vox` assets (`< 5 MiB` total) via shared `(Arc<Prefab>, Rot)` placements: West Portal tympana, `28` *Galerie des Rois* statues, `16` verdigris-copper *flèche* apostles/evangelists, chimera gallery gargoyles, Cavaillé-Coll organ, choir stalls, high altar *Pietà*, and candlelit nave chandeliers (`--shot organ|chimeras|choir`).
- **Files touched:** `apps/notre-dame/assets/prefabs/`, `apps/notre-dame/assets/materials.txt`, `apps/notre-dame/src/{fleche,furnishings,lib,sculptures,shots}.rs`, `apps/notre-dame/tests/cpu/sculptures.rs`
- **Done when:** `sculptures.rs` (`< 3 s`) asserts total committed `.vox` prefab bytes `< 5 MiB`, unique `Arc<Prefab>` reuse across repeated kings/chimeras/stalls/chandeliers (`< 16 MiB` runtime `Prefab` RAM), `metallic` verdigris rows on the `16` spire statues, and emissive wax-flame rows on chandeliers/votives illuminating `choir` at `--time 22:00`.

### Phase 3: Grown Île de la Cité trees (`apps/flora`), `--path notre-dame` tour and NFR §2/§3/§5/§7 batch
- **Owner skill:** dev
- **What:** Plant grown broadleaf and willow trees in Square Jean-XXIII and along Seine quays by reusing `apps/flora` recipes (`Plan 0199`, scaled to `5 cm`), wire deterministic `--path notre-dame` (`bench` and `tour` from Parvis through Nave, Roses, *"La Forêt"* and *Flèche* to Quai), add `gpu_notre_dame_golden.rs`, and log RTX 3080 NFR readings.
- **Files touched:** `apps/notre-dame/Cargo.toml`, `apps/notre-dame/src/{island,lib}.rs`, `crates/svet-runtime/src/tester.rs`, `apps/flythrough/src/path/{mod,takes}.rs`, `apps/flythrough/src/cli/parse.rs`, `apps/flythrough/tests/cpu/path.rs`, `apps/flythrough/tests/gpu_notre_dame_golden.rs`, `apps/tester/tests/cpu/run.rs`, `docs/flythrough.md`, `docs/plans/logs/0179.md`
- **Done when:** `--path notre-dame` passes air-clearance and determinism checks (`< 3 s`), `gpu_notre_dame_golden` renders deterministic lavapipe stills (`< 9 s` gate test for `north-rose` bounded rig; full streamed `parvis`/`nave` marked `#[ignore = "soak"]` if `> 10 s` on lavapipe), and `docs/plans/logs/0179.md` logs full RTX 3080 (`Floor`, `High`, `Rich`) frame, VRAM, RAM and flight-sync p99 tables.

### Phase 4: Owner flagship showcase window across day, golden hour and candlelit night
- **Owner skill:** human
- **What:** Fly, walk (`F5`) and run `--path notre-dame --path-mode tour` on Linux across `parvis`, `nave`, `north-rose`, `south-rose`, `organ`, `choir`, `forest`, `fleche`, `chimeras` and `quai` at noon, `17:30` golden hour and `22:00` candlelit night across `Floor` and `Rich`.
- **Files touched:** `docs/plans/logs/0179.md`
- **Done when:** The owner approves the stained-glass rose shafts, sunless North Rose cobalt sky bleed, candlelit choir and chandeliers, sculptures, grown park trees, and `60 fps` flight smoothness.

### Phase 5: Apply window polish, record `ADR-0132` outcome, bless goldens and file `nfr.md` standings
- **Owner skill:** dev
- **What:** Apply Phase 4 window polish (came-aware smooth froxel stained-glass shafts, visible stained glass from outside, warm pre-bake and settled `22:00` chandelier lighting, and `H Hide` belt pill hint), append `## Outcome` on `ADR-0132`, bless `gpu_notre_dame_golden` (`gpu_hud_golden` if belt pill moves) on lavapipe, and update `docs/backlog.md` and `docs/nfr.md`.
- **Files touched:** `apps/notre-dame/`, `crates/svet-render/src/shaders/`, `apps/flythrough/src/{notre_dame.rs,entities/belt.rs}`, `apps/flythrough/tests/`, `docs/adrs/0132-pull-evaluated-5-cm-hybrid-cathedral-source-and-shared-prefabs.md`, `docs/nfr.md`, `docs/nfr/02-frame-budget.md`, `docs/nfr/03-memory.md`, `docs/backlog.md`, `docs/plans/logs/0179.md`
- **Done when:** `gpu_notre_dame` and `gpu_notre_dame_golden` pass at `0.0000 %` on lavapipe, workspace gate and `ci-cheap.mjs` (`23/23`) exit 0, and `docs/nfr.md` §2/§3/§5/§7 record the `5 cm` Notre-Dame flagship standings on RTX 3080 Laptop and Ryzen 9 5900HS.

## Data shapes

```rust
// illustrative: apps/notre-dame/src/glass.rs (compact radial rose orthophoto lookup)
pub struct RosePlate {
    pub radius_vox: i32,       // 129 voxels = 6.45 m radius (12.9 m diameter)
    pub grid_edge: u16,        // 258 x 258 quantized glass-row indices (RLE in repo)
    pub base_material: MaterialId, // first of 192 TRANSLUCENT stained-glass rows
}
```

## Budgets

- **`docs/nfr.md` §2 Frame (`<= 16.6 ms` RTX `Floor` & `Rich` under `ADR-0136`):** `PackedClass::Wide` bricks (`18` units = `1,152 B`) occur only inside the thin stained-glass window planes (`< 3 %` of cathedral `Full` bricks), while `walk.saw_translucent` gates `tlookup` to glazed rays (`<= 40 cm` metric cap, `ADR-0131`). Chandeliers use baked `bake::Store` wax-flame emitters rather than exceeding `MAX_LIGHTS = 16` analytic shadow rays.
- **`docs/nfr.md` §3 Memory & Repo size:** Committed `.vox` + RLE glass assets stay `< 5 MiB` total in git; shared `(Arc<Prefab>, Rot)` placements add `< 16 MiB` RAM; total `RESIDENCY_FULL` (`r_full = 32, r_lod = 34`) world mirror stays `< 1.1 GB <= 3.0 GB` VRAM and `< 2.1 GB <= 4.0 GB` RAM.

## Risks & open questions

- **Public-domain/CC0 orthophoto provenance:** Every rose/lancet source image must be pre-1929 public domain (e.g., Lassus/Viollet-le-Duc chromolithographs and early French *Monuments Historiques* glass plates) or explicit `CC0` / `Wikimedia` PD-old scans documented by URL, author, year and license in `apps/notre-dame/assets/SOURCES.md`; zero `CC-BY-NC` or unverified web scrapes.
- **Emitter candidate concentration from dozens of nave chandelier candles:** Keep chandelier flame voxel counts compact (`1–2` exposed flame voxels per candle cluster, `ADR-0025` near-emitter power-over-distance table) so `bake::Store` converges cleanly within `BAKE_SE = 0.5` levels without starving `BakeQueue`.

## What this plan does NOT do

- Does not add liturgical organ audio synthesis or bell peal soundtracks (`svet-audio` provides general HRTF/reverb; audio assets stay out of scope unless asked).
- Does not add crowds of walking NPC visitors (`svet-entity` pathfinding over `walkable` grids remains in `docs/backlog/entities.md`).

## What this removes

- Replaces Slice 1's unglazed/placeholder rose and lancet apertures with full polychrome `TRANSLUCENT` stained glass and lead cames.

**Knob growth:** `+0` flags, `+0` render settings rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-28 | architect | 1, 2, 3, 5 | Pre-lane drift sync at `v0.102.0`: aligned with `Plan 0178` modules (`fleche.rs`, `lib.rs`, `flythrough/src/notre_dame.rs` `RESIDENCY_FULL = (32, 34)`) and accepted `ADR-0132`, reused `apps/flora` broadleaf/willow recipes (`Plan 0199`) in Phase 3, and listed `svet-runtime/src/tester.rs` + `path/{mod,takes}.rs`. |
| 2026-12-28 | architect | 4, 5 | Morning window (`wave3-morning1` Run 1) polish scope in Phase 5: smooth came-aware stained-glass froxel shafts (`crates/svet-render/src/shaders/`), exterior rose/lancet stained-glass visibility, warm pre-bake + settled `22:00` chandelier lighting (`apps/flythrough/src/notre_dame.rs`), and `H Hide` belt pill hint (`entities/belt.rs`). |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Public-domain/CC0 rose and lancet stained-glass projection (`192` `TRANSLUCENT` rows) | dev | done (deviations: updated `masonry.rs` rose ray test, `determinism.rs` pins, `facade.rs`/`vaults.rs` glazing call sites) |
| 2: Bespoke in-repo `.vox` sculptures, copper apostles and candlelit furnishings | dev | done (deviations: updated `determinism.rs` pins, `SOURCES.md`, added `--time 22:00` candlelit choir check in `gpu_notre_dame.rs`) |
| 3: Grown Île de la Cité trees (`apps/flora`), `--path notre-dame` tour and NFR §2/§3/§5/§7 batch | dev | done (deviations: appended 8 flora rows in `materials.txt`, updated `Cargo.lock`) |
| 4: Owner flagship showcase window across day, golden hour and candlelit night | human | done (morning window 2026-12-28; Run 1 polish routed to Phase 5) |
| 5: Apply window polish, record `ADR-0132` outcome, bless goldens and file `nfr.md` standings | dev | done (deviations: updated `frame_prepare.rs` and `determinism.rs` pins, blessed `belt_holstered.png` alongside `notre_dame_north_rose.png`) |

### Notes

- **Phase 1 (`apps/notre-dame`, `apps/flythrough`):**
  - Updated `apps/notre-dame/src/{facade,vaults}.rs` (inside named crate) to pass `RoseKind` to `rose_tracery_at` and glaze transept triforium and apse clerestory lancets behind stone bar tracery.
  - Updated `apps/notre-dame/tests/cpu/masonry.rs` (rose petal ray check now expects the `2`-voxel `10 cm` `TRANSLUCENT` glass pane inside each aperture per "What this removes") and `apps/notre-dame/tests/cpu/determinism.rs` (re-pinned near and clip hashes after glazing; 1-thread == 4-thread invariant intact).
  - Appended `nd-lead-came` + `192` contiguous `nd-glass-000`..`nd-glass-191` rows at the end of `apps/notre-dame/assets/materials.txt` without touching existing rows `1..91`.
  - In `gpu_notre_dame.rs`, the bounded `south-rose` floor projection check disables open-boundary live sky rays (`sky_rays_off: true`) and holds `Exposure::Manual(0.25)` so missing Nave/Choir chunks do not leak outdoor sky or drive `AutoExposure` into ACES white-shoulder clipping on the 80%-shadowed floor; `north-rose` restores default lighting/hooks and bakes + renders `B > 1.8 * R` cobalt sky bleed onto north-transept stone reveals.
- **Phase 2 (`apps/notre-dame`, `apps/flythrough`):**
  - Appended `9` sculpture/furnishing material rows (`nd-verdigris`, `nd-verdigris-dark`, `nd-bronze`, `nd-organ-pipe`, `nd-choir-oak`, `nd-marble`, `nd-wax`, `nd-candle-flame`, `nd-velvet`) at the end of `apps/notre-dame/assets/materials.txt` (`218 <= 256` total standalone rows).
  - Updated `apps/notre-dame/assets/SOURCES.md` for the `13` clean-room `.vox` prefabs (`2.09 MiB < 5 MiB`), re-pinned `determinism.rs` hashes (1-thread == 4-thread intact), and added a bounded `--time 22:00` candlelit Choir GPU proof in `apps/flythrough/tests/gpu_notre_dame.rs`.
- **Phase 3 (`apps/notre-dame`, `crates/svet-runtime`, `apps/flythrough`, `apps/tester`, `docs/flythrough.md`):**
  - Appended `8` flora tree material rows (`nd-bark`, `nd-bark-dark`, `nd-leaf-1..3`, `nd-willow-1..3`) at the end of `apps/notre-dame/assets/materials.txt` (`226 <= 256` total standalone rows; existing rows `1..91` untouched) and kept Square Jean-XXIII & Seine quay tree planting localized at the end of `apps/notre-dame/src/island.rs`.
  - Updated `Cargo.lock` for the workspace path dependency `notre-dame -> flora`.
  - Logged full RTX 3080 Laptop (`Floor`, `High`, `Rich`) settled frame/VRAM/RAM, warm startup and `--path notre-dame --path-mode bench` flight-sync p99 readings in `docs/plans/logs/0179.md`.
- **Phase 5 (`crates/svet-render`, `apps/notre-dame`, `apps/flythrough`, `docs/`):**
  - Merged `main` (`4e9de10c0`), implemented all 4 morning-window polish fixes (`froxel.wgsl`, `hit.wgsl`, `facade.rs`, `notre_dame.rs`, `frame_prepare.rs`, `belt.rs`), re-pinned `determinism.rs` (`1T == 4T`), and blessed `notre_dame_north_rose.png` and `belt_holstered.png` on lavapipe (`0.0000 %` unblessed).
  - Appended Slice 3 `## Outcome` on `ADR-0132`, filed post-polish RTX 3080 Laptop `Floor` (`10.73–12.39 ms`) and `Rich` (`13.98–15.99 ms`) plus `3.29–3.45 GB <= 4.0 GB` settled RSS standings in `docs/nfr.md` and `docs/nfr/{02,03,05,07}-*.md`, and noted `notre-dame` stills under `docs/backlog.md`.

### Close triggers

- **Public API changed:** `svet_runtime::tester::Scene::NotreDame` (`--path notre-dame` and new `--shot` names in `apps/flythrough` / `apps/notre-dame`)
- **Budget readings:** `docs/nfr.md` §2 (`Floor`, `Rich`), §3 (`r_full = 32, r_lod = 34` VRAM/RAM), §5 (`--path notre-dame` flight sync p99) and §7 (warm startup) on RTX 3080 Laptop and Ryzen 9 5900HS (`b0e85f8c5`)
- **Tip check:** `scripts/lane.sh tip` exit 0 at `b0e85f8c5` (`7/7` sole tests on lavapipe in `116.7 s`, `ci-cheap.mjs` `23/23` in `2.7 s`)
- **Outstanding `human` phases:** none (Phase 4 completed; Phase 5 re-check binary staged at `live/bin/flythrough-p5`)

## Followups
