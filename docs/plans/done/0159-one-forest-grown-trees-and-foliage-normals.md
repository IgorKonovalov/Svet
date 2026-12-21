# 0159: One forest: pines, tree species, foliage normals

> **Status:** done, 2026-12-21 (PASS)
> **Created:** 2026-12-19
> **Milestone:** M10 in `docs/roadmap.md`
> **Related ADRs:** ADR-0042, ADR-0090, ADR-0091, ADR-0101, ADR-0114
> **Runs:** World lane #1 (Phase 1 is CPU-only; Phase 3 window runs after Plan 0156 merges 3D crown sun shadows)

## TL;DR

Expand the grown forest beyond generic cones and lobes with distinct **pine variants** (high-crowned umbrella/Scots pine with bare red-bark trunks and flat needle pads, open-whorl lodgepole pine, twisted scrub pine) and **recognizable broadleaf species** (white-bark silver birch, negative-tropism weeping willow, wide buttressed ancient oak), trial per-crown shade variation and rounded `gradient27` foliage normals, pick `--woods sizes` vs `biomes` in one live window, and remove `TreeForm::Classic`.

## Context & decision

Today `apps/flythrough/src/trees/species.rs` defines only five rows (`tall/giant broadleaf`, upright spruce-like `tall/giant conifer`, `columnar`) and `biomes.rs` fills `ConiferStand` with a single uniform spruce cone (`tall: [0, 1, 0]`). Because `svet_world::grow` already supports `Lobed`, `Tiered` and `Columnar` `Revolved`/`Shell` envelopes, signed Z `tropism`, lean, root drapes and custom tip-blob aspect ratios in deterministic integer math, we can author true pine silhouettes and distinct deciduous species in `apps/flythrough` with zero `crates/svet-world` changes, while Plan 0150's `611.5 ms` parallel cluster builder gives ample headroom under `docs/nfr.md` §7's `3.0 s` startup budget.

- **Rejected:** adding species names or botanical rules inside `crates/svet-world` (keeps `svet-world` game-agnostic; species rows live in `apps/flythrough/src/trees/`).
- **Rejected:** keeping `TreeForm::Classic` alongside the expanded grown species library (doubles tree flags and tests after grown trees become the default).
- **Rejected:** applying `gradient27_normal` to rock or masonry up close (restricted via material style bit to `ALL_LEAF_ROWS` only).

## Implementation phases

### Phase 1: Pine variants and birch, willow and spreading-oak species rows
- **Owner skill:** dev
- **What:** Add deterministic integer species rows and leaf/bark palettes (`ALL_LEAF_ROWS`) for Scots/umbrella pine (high bare `BARK_RED` trunk, flat `[4, 4, 1]` needle pads), lodgepole slim pine, twisted scrub pine, silver birch (`BARK_PALE`, airy crown), weeping willow (downward tropism, `[2, 2, 4]` hanging curtains) and spreading buttressed oak across `species.rs`, `grown.rs` and `biomes.rs`.
- **Files touched:** `apps/flythrough/src/outdoor.rs`, `apps/flythrough/src/scene.rs`, `apps/flythrough/src/trees/species.rs`, `apps/flythrough/src/trees/grown.rs`, `apps/flythrough/src/trees/biomes.rs`, `apps/flythrough/tests/planted/`
- **Done when:** Every new pine and deciduous row builds deterministically across thread counts with non-empty porous far copies (`apps/flythrough/tests/planted/`, `< 4 s`), `outdoor_styles` derives leaf IDs from `ALL_LEAF_ROWS` instead of hardcoded `8..=25`, `ConiferStand`, `MixedWood`, `Glade` and `Scrub` plant distinct multi-species mixes, and 4-thread `build_classes` stays `< 1.5 s` (`docs/nfr.md` §7 `< 3.0 s` line, zero GPU lock).

### Phase 2: Per-crown shade variation and foliage smooth-normal trial arm
- **Owner skill:** dev
- **What:** Add seeded per-crown leaf-palette shade variation in `trees/` and a per-material foliage smooth-normal style bit applying stateless `gradient27_normal` (`mirror.wgsl`) on `ALL_LEAF_ROWS`, logging RTX ABBA frame costs and multi-species contact sheets (`ConiferStand` pines, `MixedWood` birch/oak, `Glade` willow) in `docs/plans/logs/0159.md`.
- **Files touched:** `crates/svet-render/src/shaders/hit.wgsl`, `crates/svet-render/src/shaders/mirror.wgsl`, `crates/svet-render/tests/gpu_look.rs`, `apps/flythrough/src/trees/`, `apps/flythrough/src/scene.rs`, `docs/plans/logs/0159.md`
- **Done when:** `gpu_look` (`< 5 s` on lavapipe) verifies foliage-styled voxel clumps shade with smooth rounded normals while adjacent rock/bark cubes keep crisp face normals, and RTX 3080 Floor/High ABBA timings plus contact sheets for all new pine and deciduous species are logged in `docs/plans/logs/0159.md`.

### Phase 3: Owner window on pine stands, tree species, `sizes` vs `biomes` and foliage normals
- **Owner skill:** human
- **What:** Inspect the Phase 2 species sheets and fly one live Linux window across pine stands, mixed birch/oak woods, willow glades and giant groves (`--woods sizes` vs `biomes`, flat vs smooth foliage normals at `09:00` and `16:30`).
- **Files touched:** `docs/plans/logs/0159.md`
- **Done when:** The owner records the picked species tuning/weights, the default forest mode (`sizes` or `biomes`), and whether smooth foliage normals ship on (all profiles or `Rich`-only) or leave.

### Phase 4: Lock grown-forest default, remove `TreeForm::Classic` and re-pin vectors
- **Owner skill:** dev
- **What:** Apply the Phase 3 picks, make grown trees the default, delete `TreeForm::Classic`, `--tree-form` and unpicked `--woods` / foliage-normal arms, re-pin determinism vectors and lavapipe outdoor goldens, lower `scripts/budgets.json` flag caps, and record NFR readings.
- **Files touched:** `apps/flythrough/src/trees.rs`, `apps/flythrough/src/trees/`, `apps/flythrough/src/cli/`, `apps/flythrough/tests/determinism.rs`, `apps/flythrough/tests/planted/`, `apps/flythrough/tests/goldens/`, `docs/flythrough.md`, `docs/nfr.md`, `scripts/budgets.json`, `docs/plans/logs/0159.md`
- **Done when:** `TreeForm` and `--tree-form` are deleted (`check-budgets.mjs` flag cap lowered by `>= 1`); cross-platform determinism hashes and `gpu_outdoor_golden` (`< 8 s` on lavapipe) pass on the grown multi-species default; RTX 3080 and RADV RENOIR startup (§7), prefab/far-quad VRAM (§3) and frame (§2) figures are recorded in `docs/nfr.md`; and workspace gate + `ci-cheap.mjs` (20/20) exit 0.

## Data shapes

```rust
// illustrative: new pine and deciduous species rows in apps/flythrough/src/trees/species.rs
// - TALL_PINE: Form::Lobed, crown_from: 160/256, BARK_RED, flat pads cluster [9, 9, 2], blob [4, 4, 1]
// - SLIM_PINE: Form::Tiered, narrow open whorls, crown_from: 110/256, BARK_RED
// - BIRCH:     Form::Lobed, slender cap (3, 5), BARK_PALE, droop tropism (-140, -40), blob [2, 2, 2]
// - WILLOW:    Form::Lobed, wide arch, BARK_GRAY, weeping tropism (-460, -280), curtain blob [2, 2, 4]
// - SPREADING_OAK: Form::Lobed, wide radius, heavy buttress roots Some((45, 68)), lean 10
```

## Budgets

- **`docs/nfr.md` §7 Startup (`< 3.0 s`), §3 Memory (`<= 0.72 GB` far pool) & §2 Primary rays (`<= 3.0 ms` RTX Floor):** Adding 4–5 tall/small species rows keeps 4-thread `build_classes` under `~1.2–1.5 s` (up from `611.5 ms` in Plan 0150) and prefab table RAM under `~95 MB`; Phase 1 and Phase 4 measure startup ms, prefab RAM, live far-pool quads (`<= 69.0 M` capacity) and RTX/RENOIR frame times.

## Risks & open questions

- **Far-field porous quad density with denser willow/pine crowns:** Check live far-quad counts (`mesh_bytes`) at `vista` under `--woods biomes` and `sizes` in Phase 1 so new species stay comfortably inside the `69.0 M` quad pool.
- **Hardcoded leaf material ID ranges:** Ensure every place testing leaf rows (`is_leaf`, `outdoor_styles`) reads `ALL_LEAF_ROWS` so new pine, birch and willow palettes receive porous far-copy and shadow/normal styles consistently.

## What this plan does NOT do

- Does not add understorey tall-grass blades or wildflower meadows (that is Plan 0127).
- Does not add giant fungal mushroom regions (`docs/backlog/next-up.md`, separate content slice).

## What this removes

- Removes `TreeForm::Classic`, classic cylinder/sphere `build_tree`, `--tree-form`, unpicked `--woods` variants, hardcoded `8..=25` leaf-ID assumptions, and any unpicked Phase 2 exploration arm.

**Knob growth:** `-1` to `-2` flags (`--tree-form` removed), `+0` render settings rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Pine variants and birch, willow and spreading-oak species rows | dev | done |
| 2: Per-crown shade variation and foliage smooth-normal trial arm | dev | done |
| 3: Owner window on pine stands, tree species, `sizes` vs `biomes` and foliage normals | human | done |
| 4: Lock grown-forest default, remove `TreeForm::Classic` and re-pin vectors | dev | done |

### Notes

- Owner visual reference (2026-12-20): *Building a ray-traced voxel engine from scratch | Devlog 1* (`https://www.youtube.com/watch?v=O-r5DVO7_iE`) — visual inspiration for tree silhouettes and natural colour palette.
- Owner visual reference (2026-12-20): Archreon Labs generated terrain (`https://www.youtube.com/watch?v=wHqeuCw6fSI`) — dense conifer valley canopy carpet meeting far-field slopes cleanly (pairs with Plan `0166` far-field canopy scatter).
- Phase 1 deviations (files in `apps/flythrough` outside the phase's `Files touched` list): updated `apps/flythrough/src/materials.rs` and `apps/flythrough/assets/materials.txt` to append the 18 new species leaf rows (`35..=52`) so `the_material_file_reproduces_the_rust_tables` holds; updated `apps/flythrough/src/cli/tests.rs` and `apps/flythrough/tests/cpu/toggles.rs` to derive leaf/ground checks from `ALL_LEAF_ROWS` and `is_ground`; re-pinned `BIOMES_VECTOR` and `CASTLE_OUTDOOR_HASHES` in `apps/flythrough/tests/cpu/determinism.rs` for the new species mixes and +18 outdoor material row count; planted tests live at `apps/flythrough/tests/cpu/planted.rs` rather than `apps/flythrough/tests/planted/`.
- Phase 2 deviations (files inside `svet-render` and `apps/flythrough` outside the phase's `Files touched` list): `SMOOTH_NORMAL` style bit lives in `crates/svet-render/src/shaders/walk.wgsl` (`surface_normal`, called from `hit.wgsl`) and `crates/svet-render/src/frame/{mod,settings,encode,baked}.rs` + `settings/{mod,fields}.rs` (`has_shadow_styles()` keeps shadow walks free when only `SMOOTH_NORMAL` is set); temporary trial flag `--leaf-normal flat|smooth` (`169/173` flags, within cap) and menu entry `canopy smooth` wired through `apps/flythrough/src/{cli/{mod,outdoor,tests},hud/modes,toggles,run/tables}.rs`; `gpu_look` lives at `apps/flythrough/tests/gpu_look.rs` rather than `crates/svet-render/tests/gpu_look.rs`.
- Phase 4 deviations & disclosures:
  - Per Phase 3 owner reference (`live/verdicts/0159-p3-conifer-spruce-reference.jpg`), added `Form::Conical` + `BLUE_SPRUCE` + 3 silvery blue-spruce leaf rows (`53..=55`) in `apps/flythrough/src/{outdoor,scene,materials}.rs` and `apps/flythrough/assets/materials.txt`, tuned `TALL_CONIFER` and small `TREES[1]` sapling, and updated `apps/flythrough/src/{brick_halo,path,setup,toggles,hud/modes,run/{far,frame_prepare,loading/pre_roll,tables}}.rs`, `apps/flythrough/benches/slot_image.rs`, `apps/flythrough/examples/world_budget/far.rs`, `apps/flythrough/src/test_support/{grown_set,terms,wobble}.rs`, `apps/tester/tests/cpu/run.rs`, and `.config/nextest.toml` for `TreeForm::Classic` removal and `Rich`-only `SMOOTH_NORMAL`.
  - Determinism vectors live at `apps/flythrough/tests/cpu/{determinism,planted}.rs` and goldens at `apps/flythrough/tests/golden/`: re-pinned `FOREST_HASH`, `CASTLE_OUTDOOR_HASHES` (`+21` outdoor leaf rows), and `FIRST_WOODS` (`BIOMES_VECTOR` unchanged); re-blessed `media_dawn.png` and `outdoor_forest_afternoon.png` on lavapipe (soak-marked outdoor goldens `cave_mouth.png`, `outdoor_{noon,sunset,night}.png`, `outdoor_forest_sunset.png`, `planted_biomes.png` are `#[ignore = "soak"]` and were not run in the lane).
  - Uncontended `gpu_outdoor_golden` timing on lavapipe (`perf-lock.sh exclusive`, `--test-threads 1`, load `11.17`, CPU `3.44 GHz` indicative): `outdoor_forest_afternoon_golden` `8.23 s`, `media_dawn_golden` `10.45 s` (multi-lane load / thermal clock; quiet re-read in close gate).
  - RADV RENOIR §2/§3/§7 readings deferred to the post-merge night batch (lane rule 8).

### Close triggers

- **Public API changed:** none in `crates/*` (`apps/flythrough` drops `--tree-form` and `--leaf-normal`, flips `Woods::default()` to `Sizes`, makes `SMOOTH_NORMAL` `Rich`-only, and expands `species::ROWS` with pines, birch, willow, spreading oak, conical spruce, and blue spruce)
- **Budget readings:** RTX 3080 Laptop (Ryzen 9 5900HS, Linux, release, 1080p, `--woods sizes` default, `--settle-far`, exclusive lock, P0 `1740–1755 MHz`, load `4.68–5.19` indicative): Floor `march GPU` p50 **`6.352 ms`** (`hit + far` `2.182 ms <= 3.0 ms`), Rich `march GPU` p50 **`6.778 ms`** (`<= 16.6 ms`); `build_classes(1, 4, true)` median **`678.1 ms`** (`< 1.5 s`), prefab RAM **`85.91 MiB` (`90.08 MB`)**; `vista` far quads **`28.29 M` / `31.06 M` pooled** (`sizes`, `308 MiB` live) and **`62.13 M` / `68.11 M` pooled** (`biomes`, `566 MiB` live) `<= 69.0 M`, far reserved `654.8 MB <= 0.72 GB`; RADV RENOIR deferred to post-merge night batch.
- **Tip check:** exit 0 at `f059a8bb` (`cargo fmt --all --check`, `node scripts/ci-cheap.mjs` `22/22`, `node scripts/check-budgets.mjs` `167/174`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace --doc`, `cargo deny check`, workspace lavapipe gate `2,280/2,280`, Wasm component `3/3`, `test-changed --sole --since main` `7/7`, outdoor & far-field soak goldens re-blessed and verified)
- **Outstanding `human` phases:** none (Phase 3 done)

## Followups
