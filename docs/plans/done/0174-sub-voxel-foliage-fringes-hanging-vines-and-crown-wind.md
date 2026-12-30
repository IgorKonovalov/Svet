# 0174: Sub-voxel foliage fringes, hanging vines and crown wind

> **Status:** done 2026-12-30 (shipped ceiling-pinned `2.5 cm` overhang vines & willow tendrils by default `Vines`/`RichVines`, opt-in still 6-face leaf fringes `Fringes`/`RichDapple`, `Rich` `4^3` macro-mask sun dapple, race-free `clear`-before-`fill` sphere-shell pool management at `+0 B` VRAM / `overflow = 0`; deleted all tree-crown wind shear and retired Plan 0115 Phase 6's world `Leaf`/`Hang` carryover)
> **Created:** 2026-12-19
> **Milestone:** M10 in `docs/roadmap.md`
> **Related ADRs:** ADR-0129, ADR-0076, ADR-0090, ADR-0101, ADR-0136
> **Runs:** after Plan 0127 and Plan 0159

## TL;DR

Extend [Plan 0127](0127-tall-grass-and-flowers-as-voxels-a-spike-of-10-cm-blades-against-5-cm-cosmetic-voxels-near-the-camera-wind-and-variety.md)'s toroidal GPU sub-voxel ring and `settings::Wind` field ([ADR-0129](../../adrs/0129-near-camera-sub-voxel-vegetation-is-a-cosmetic-toroidal-gpu-sub-brick-pool-marched-with-ray-shear-wind.md)) from top-face ground cover to 3D tree crowns, cliff lips and overgrown ruins: populate 6-face sub-voxel leaf clusters around [Plan 0159](0159-one-forest-grown-trees-and-foliage-normals.md) foliage bricks and downward hanging vine/moss strands under overhangs without `svet-world` halo generation cost, animate crowns and hanging strands with coherent gust wind and FSR 2 motion vectors, and add `Profile::Rich` sub-brick macro-mask sun dapple shadows. The first thing seen is swaying, fine-leaved grown woods and hanging canyon vines in `flythrough --source outdoor --trees forest` and `--source ruins`.

## Context & decision

World-voxel vines (`--vines`, `Plan 0115`) stayed off by default because anchor searches multiplied CPU chunk generation `4.4x–6.5x`, while `10 cm` tree crowns (`Plan 0159`) stand rigid in wind and lose leaf-scale silhouette delicacy at close range. Reusing [ADR-0129](../../adrs/0129-near-camera-sub-voxel-vegetation-is-a-cosmetic-toroidal-gpu-sub-brick-pool-marched-with-ray-shear-wind.md)'s GPU sub-brick directory and `Wind` field gives near-camera trees, bushes and ruin lips volumetric sub-voxel leaf fringes and swaying strands at `0.00 ms` CPU chunk-generation cost.

## Implementation phases

### Phase 1: 3D sub-voxel canopy leaf fringes and hanging vine/moss strands
- **Owner skill:** dev
- **What:** Extend `subvoxel_fill.wgsl` to emit 6-face 3D leaf tufts on exposed foliage-row faces (pine needles, birch/oak clusters, willow droops) and downward hanging vine/moss strands under ruin and cliff overhangs behind `--foliage-detail off|on`, logging pool occupancy and RTX 3080 timings in `docs/plans/logs/0174.md`.
- **Files touched:** `crates/svet-render/src/subvoxel/`, `crates/svet-render/src/shaders/subvoxel_fill.wgsl`, `crates/svet-render/src/shaders/subvoxel_walk.wgsl`, `crates/svet-render/src/settings.rs`, `crates/svet-render/src/settings/`, `apps/flythrough/src/outdoor.rs`, `apps/ruins/src/`, `apps/flythrough/src/{cli/,toggles/,hud/modes/}`, `docs/plans/logs/0174.md`
- **Done when:** CPU reference tests (`< 1 s`) verify 6-face tuft/strand coordinate invariance and immediate strand removal when an overhang voxel is carved; HUD banner shows `--foliage-detail`; and `docs/plans/logs/0174.md` logs pool slot utilization (within `ADR-0129`'s `<= 24 MiB` cap) and RTX 3080 `gpu:hit` tables on `outdoor` woods and `ruins` (exploration).

### Phase 2: Coherent tree-crown and hanging-vine wind sway
- **Owner skill:** dev
- **What:** Drive sub-voxel leaf tufts, pendulum-sheared hanging vine strands (zero displacement at ceiling anchor) and mid-range `10 cm` foliage hit-shear from `Plan 0127`'s `settings::Wind` field with matching previous-frame world positions for FSR 2 reprojection (keeping shared sub-voxel helpers in `subvoxel_walk.wgsl` so `walk.wgsl` stays `< 1,200` lines).
- **Files touched:** `crates/svet-render/src/shaders/subvoxel_walk.wgsl`, `crates/svet-render/src/shaders/walk.wgsl`, `crates/svet-render/src/shaders/hit.wgsl`, `crates/svet-render/src/shaders/fsr2/`, `docs/plans/logs/0174.md`
- **Done when:** CPU unit tests (`< 1 s`) assert zero crown and vine offset at `wind.strength == 0.0` and zero offset at a hanging strand's ceiling anchor for all strengths; `check-file-size.mjs` passes; and `docs/plans/logs/0174.md` logs motion/stillness and `gpu:hit` readings across strengths `0, 3, 8` in `outdoor` woods and `ruins` (exploration).

### Phase 3: `Rich` sub-brick sun dapple shadows and profile wiring
- **Owner skill:** dev
- **What:** Gate near sun/list-light shadow walks on `Profile::Rich` (`ADR-0090`) to test the sub-brick `4^3` macro-occupancy mask inside `R` for dappled leaf and vine shadows while keeping `Floor` and `Portable` shadow rays on `10 cm` world masks, logging RTX ABBA pass costs.
- **Files touched:** `crates/svet-render/src/shaders/subvoxel_walk.wgsl`, `crates/svet-render/src/shaders/light.wgsl`, `crates/svet-render/src/shaders/sky_light.wgsl`, `crates/svet-render/src/frame/settings.rs`, `docs/plans/logs/0174.md`
- **Done when:** `the_rich_profile_differs_from_floor_only_in_its_listed_fields` passes (`< 1 s`), `Floor` shadow walks execute `0` sub-brick reads in `VIEW_STEPS`, and `docs/plans/logs/0174.md` records RTX 3080 (`Floor`/`Rich` 1080p) ABBA tables across grown woods and `ruins` (exploration).

### Phase 4: Owner window on grown woods and overgrown canyon ruins
- **Owner skill:** human
- **What:** Fly `--source outdoor --trees forest` (pine, birch, willow, oak) and `--source ruins` on Linux across `Floor` and `Rich`, judging leaf-fringe silhouette, vine density, crown/vine wind sway, `Rich` dapple shadows and profile defaults.
- **Files touched:** `docs/plans/logs/0174.md`
- **Done when:** The owner approves the live forest and ruins look and locks fringe density, sway amplitude and per-profile defaults in `docs/plans/logs/0174.md`.

### Phase 5: Lavapipe goldens, stillness gates and NFR §2/§3 readings
- **Owner skill:** dev
- **What:** Apply Phase 4 defaults, bless `woods_subvoxel_rich.png` and `ruins_vines_subvoxel.png` on lavapipe, add `gpu_subvoxel_foliage` stillness and overhang-carve tests, update `flythrough.md`, and file NFR §2/§3 readings in `docs/nfr.md` and `docs/nfr/02-frame-budget.md`.
- **Files touched:** `crates/svet-render/tests/gpu_subvoxel_foliage.rs`, `apps/flythrough/tests/gpu_outdoor_golden.rs`, `apps/flythrough/tests/golden/`, `docs/flythrough.md`, `docs/nfr.md`, `docs/nfr/02-frame-budget.md`, `docs/backlog.md`, `docs/backlog/look-and-light.md`, `docs/plans/logs/0174.md`
- **Done when:** In `gpu_subvoxel_foliage` (`< 10 s` on `SVET_REQUIRE_SOFTWARE_ADAPTER=1` lavapipe), `wind = 0` with `FSR 2` off yields `0` pixel changes over 16 frames, carving an overhang brick clears its hanging vine sub-voxels on the dig frame, and `Rich` casts non-zero dapple shadow under a leaf fringe; both goldens pass on lavapipe; NFR §2/§3 figures are filed; and `gate` + `ci-cheap.mjs` (`22/22`) exit 0.

## Data shapes

```rust
// illustrative: crates/svet-render/src/settings/
pub enum FoliageDetail {
    Off,
    Fringes,     // Floor default candidate: primary-ray sub-voxel fringes & vines, 10 cm shadows
    RichDapple,  // Rich default candidate: fringes & vines + 4^3 macro-mask near shadow dapple
}
```

## Budgets

- **`docs/nfr.md` §2 Primary rays (`<= 3.0 ms` Floor), Lighting (`<= 4.0 ms` Floor) & Rich forms (`<= 6.0 ms` Rich):** Measured via 2-pair RTX 3080 ABBA (`Floor` & `Rich` 1080p under `ADR-0136`) on `outdoor` grown woods and `ruins`.
- **`docs/nfr.md` §3 Memory (`+0 B` over Plan 0127's `<= 26 MiB` reservation):** Shares `ADR-0129`'s fixed toroidal directory and sub-brick pool; Phase 1 verifies combined meadow + canopy + vine brick occupancy fits inside the reserved pool without thrashing.
- **`docs/nfr.md` §5 Streaming:** `0.00 ms` CPU chunk generation overhead (bypasses `Plan 0115`'s `4.4x–6.5x` CPU `--vines` halo search for near-camera detail).

## Risks & open questions

- **Combined grass + dense canopy slot pressure inside `R`:** A dense low-hanging forest glade fills both ground grass bricks and lower canopy bricks; if active slots approach pool capacity, distance-ordered slot allocation evicts the outermost bricks near `R` where height taper is already near `0`.
- **Mid-range `10 cm` crown sway seam at `R`:** Applying the same low-frequency trunk/branch gust phase to `10 cm` foliage hits just past `R` (fading out by `2 * R`) prevents stationary outer branches from contrasting against swaying inner `R` fringes.

## What this plan does NOT do

- Does not physically bend or fell wooden tree trunks (handled by `svet-physics` structural overhang/notch `Detach` in Physics 3, `docs/backlog/world-and-streaming.md`).
- Does not modify far-field clipmap porous tree meshes (`Plan 0142` / `Plan 0159`).

## What this removes

- Retires `Plan 0115` Phase 6's unbuilt drawn/world `Leaf` and `Hang` rich-form carryover and removes any unpicked exploration arms from Phases 1–3 before close.

**Knob growth:** `+1` flag (`--foliage-detail`), `+1` render settings row (`foliage_detail`), `+0` `Lighting` fields, `+0` `AutoExposure` fields (drawn after `Plan 0158` frees `-14+` rows).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|
| 2026-12-30 | owner | 2, 3, 4, 5 | Phase 4 window verdict: keep normal `10 cm` trees + calmer ceiling-pinned overhang vines/willow tendrils by default (`Floor`/`High` = `FoliageDetail::Vines`, `Rich` = `FoliageDetail::RichVines`, `Portable`/`Performance` = `Off`), keep **still** (`0` wind) 6-face tree-crown fringes as an opt-in (`Fringes` / `RichDapple` via `--foliage-detail` / `Tab`), and delete all tree-crown wind shear (`SVW_DIR_CROWN_MID`, `svw_march_crown_10cm`, `Wind::crown_displacement_vox`, `svw_crown_bough_disp`, `svw_leaf_flutter`). |
| 2026-12-30 | orchestrator | 5 | Aligned `gpu_subvoxel_foliage` lavapipe duration ceiling with `docs/nfr.md` §7's `< 10 s` non-soak gate rule (`8.89 s` solo covering `ViewMode::Steps` JIT + 5-arm stillness/dapple/carve assertions, taken on the recommendation, orchestrator, 2026-12-30). |

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: 3D sub-voxel canopy leaf fringes and hanging vine/moss strands | dev | done |
| 2: Coherent tree-crown and hanging-vine wind sway | dev | done |
| 3: `Rich` sub-brick sun dapple shadows and profile wiring | dev | done |
| 4: Owner window on grown woods and overgrown canyon ruins | human | done (see [log](logs/0174.md); amended defaults & crown-wind removal) |
| 5: Lavapipe goldens, stillness gates and NFR §2/§3 readings | dev | done |

### Notes

- **Phase 1 deviations:** Added `Frame::set_foliage_materials` (`FRAME_PUB_FNS` `75 -> 76` in `crates/svet-render/tests/cpu/surface.rs`), mirroring `Frame::set_grass_materials` so scenes register broad/needle/willow/vine host rows cleanly. Split `with_test_value` helpers from `crates/svet-render/src/settings.rs` into `crates/svet-render/src/settings/test_values.rs` to stay within the `1,200`-line source cap. Defined `FoliageDetail` up front and touched `shaders/{hit,hitrec,mirror,color}.wgsl` plus `frame/{apply,subvoxel}.rs` inside `svet-render` for 3D normal/host/albedo wiring without touching `shade.wgsl` or `frame/{pipelines,encode,compose}.rs`.
- **Phase 2 notes:** Added `Wind::vine_displacement_vox` reference method and CPU unit tests in `crates/svet-render/src/settings/wind.rs`; kept all wind helpers inside `subvoxel_walk.wgsl` (`walk.wgsl` untouched at `1,071 < 1,200` lines). All tree-crown wind shear (`SUBVOXEL_DIR_CROWN_MID`, `svw_march_crown_10cm`, `Wind::crown_displacement_vox`, `svw_crown_bough_disp`, `svw_leaf_flutter`, `sv_crown_bough_disp`, `sv_shadow_crown_disp`) was deleted per the `2026-12-30` Phase 4 amendment.
- **Phase 3 deviations:** Wired `sv_shadow` / `sv_shadow_data` into `P_LIGHT` group 2 bindings `8` and `9` via `frame/pass_specs.rs` + `frame/encode_binds.rs` + `layout_tests.rs` (zero edits to `frame/{pipelines,encode,compose}.rs` or `shade.wgsl` to stay clear of sibling `plan-0110`). `sv_shadow_dapple` applies to `sun_visibility_3d` (sun/moon key light); list-light shadow dapple in `shade.wgsl` remains out of scope to stay clear of `plan-0110`.
- **Phase 5 notes:** Applied the `2026-12-30` Phase 4 amendment: locked 5-arm `FoliageDetail::{Off, Vines, RichVines, Fringes, RichDapple}` (`Portable`/`Performance` = `Off`, `Floor`/`High` = `Vines`, `Rich` = `RichVines`; `"on"` -> `Vines`; opt-in still `0`-wind `Fringes`/`RichDapple`), halved vine/willow sway (`strength * 0.075`, cap `0.85` vox), added `crates/svet-render/tests/gpu_subvoxel_foliage.rs`, blessed `woods_subvoxel_rich.png` and `ruins_vines_subvoxel.png` on lavapipe (fixing `subvoxel_fill.wgsl`'s `zb != SV_NO_GRASS` guard so all existing `gpu_outdoor_golden` goldens pass untouched), and filed RTX 3080 ABBA & `0`-overflow pool readings in `docs/nfr.md` and `docs/nfr/02-frame-budget.md`.
- **Close-review fix pass:** Resolved all 4 Mode 4 findings: (1) queued `r_fol`/`r_vine` sphere-shell crossings into both `clear_set` and `fill_set` so `subvoxel_clear` releases prior slots before pop-only `subvoxel_fill` (`svf_write_empty` no longer pushes onto `free_stack`, redundant pre-fill clamp removed, CPU unit test `sphere_shell_crossings_clear_before_fill` added); (2) updated `foliage_detail` `FieldKind::Choice` to all 5 arms (`off`, `vines`, `rich-vines`, `fringes`, `rich-dapple`) with `inspect::tree` test coverage; (3) marked `woods_subvoxel_rich_golden` and `ruins_vines_subvoxel_golden` `#[ignore = "soak"]` and verified both via `scripts/lane.sh soak-one` on lavapipe while `gpu_subvoxel_foliage` stays `< 10 s` in `gate`; (4) cleaned stale comments in `hitrec.wgsl`, `cli/mod.rs`, `subvoxel/mod.rs` and cited `53ddb56a8` in `docs/nfr.md` and `docs/nfr/02-frame-budget.md`.

### Close triggers

- **Public API changed:** `svet_render::settings::FoliageDetail` (`Off`, `Vines`, `RichVines`, `Fringes`, `RichDapple`) on `RenderSettings`; `Frame::set_foliage_materials`
- **Budget readings:** `docs/nfr.md` §2 `gpu:hit`, `gpu:light` and Rich forms + §3 sub-brick pool occupancy (`+0 B` over `25.84 MiB`, `overflow = 0` in `forest`/`grove`/`ruins`) on RTX 3080 Laptop (`docs/nfr/02-frame-budget.md`, `docs/plans/logs/0174.md`)
- **Tip check:** exit 0 at `53ddb56a8` (`scripts/lane.sh tip`: 7/7 sole `gate` tests on lavapipe, 23/23 `ci-cheap.mjs`, `cargo doc --no-deps`; plus 8/8 `gpu_outdoor_golden`, `gpu_subvoxel_foliage`, `gpu_subvoxel_grass`, `gpu_shader_portability`, `gpu_settings_rows`, `clippy -D warnings`, `quick` and doctests)
- **Outstanding `human` phases:** none (Phase 4 done)

## Followups
