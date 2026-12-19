# 0159: One forest: grown trees and foliage normals

> **Status:** draft, 2026-12-19
> **Created:** 2026-12-19
> **Milestone:** M10 in `docs/roadmap.md`
> **Related ADRs:** ADR-0042, ADR-0090, ADR-0091, ADR-0101, ADR-0114
> **Runs:** World lane #1 (CPU/tree prep runs anytime; Phase 3 window runs after Plan 0156 merges 3D crown sun shadows)

## TL;DR

Retire the legacy procedural `TreeForm::Classic` spheres-on-cylinders forest, trial per-crown autumn/green shade variation and an opt-in smooth `gradient27` shading normal on foliage material rows so leaf clumps read rounded rather than blocky up close, let the owner pick between `--woods sizes` and `--woods biomes` (and the foliage normal) in one live window, and remove `TreeForm::Classic`, `--tree-form` and the unpicked `--woods` modes.

## Context & decision

Plan 0116 closed on `2026-12-17` with grown trees, pruned root drapes and porous far copies, and Plan 0150 cut 4-thread `--woods sizes` startup from `3.38 s` to `611.5 ms` (`docs/nfr.md` §7 met), leaving no performance blocker to making `TreeForm::Grown` the sole testbed forest. Before deleting `Classic`, we bundle two small `Next up` look trials into the same forest window: per-crown palette shade variation in the tree grower and a per-material foliage normal style bit (`MATERIAL_SMOOTH_FOLIAGE`) that applies `gradient27_normal` on leaf rows without softening rock faces.

- **Rejected:** keeping both `TreeForm::Classic` and `TreeForm::Grown` indefinitely (doubles tree tests, CLI flags and maintenance after the owner already picked grown trees on `2026-12-02`).
- **Rejected:** enabling `gradient27_normal` globally on rock and architecture near the camera (already rejected as plastic-looking and `+1.5 ms` in ADR-0042; restricting to foliage rows limits work to leaf hits).

## Implementation phases

### Phase 1: Per-crown shade variation and foliage smooth-normal trial arm
- **Owner skill:** dev
- **What:** Add deterministic seeded per-crown leaf-row shade variation to `apps/flythrough/src/trees/grown.rs` (`sizes` and `biomes`) and a material style bit applying stateless `gradient27_normal` (`mirror.wgsl`) on foliage rows at all distances, logging ABBA hit/temporal costs in `docs/plans/logs/0159.md`.
- **Files touched:** `crates/svet-render/src/shaders/hit.wgsl`, `crates/svet-render/src/shaders/mirror.wgsl`, `crates/svet-render/tests/gpu_look.rs`, `apps/flythrough/src/trees/grown.rs`, `apps/flythrough/src/scene.rs`, `docs/plans/logs/0159.md`
- **Done when:** Seeded crown variation is deterministic across thread orders (`apps/flythrough` CPU test, `< 3 s`), `gpu_look` verifies a foliage-styled sphere of cubes shades with smooth non-axis normals while adjacent rock faces keep crisp cube normals (`< 5 s` on lavapipe), and RTX Floor/High forest ABBA timings are logged in `docs/plans/logs/0159.md`.

### Phase 2: Owner window on `sizes` vs `biomes` and rounded foliage clumps
- **Owner skill:** human
- **What:** Rehearse contact sheets (`--woods sizes` vs `--woods biomes`, flat vs smooth foliage normals, close canopy, trunk-under-crown and `vista` at `09:00` and `16:30`) and fly one live Linux window to pick the default forest mode and foliage normal.
- **Files touched:** `docs/plans/logs/0159.md`
- **Done when:** The owner records the picked default forest mode (`sizes` or `biomes`), whether both or one stays, and whether foliage smooth normals ship on by default (all profiles or `Rich`-only) or leave.

### Phase 3: Make grown forest the default, remove `TreeForm::Classic` and re-pin vectors
- **Owner skill:** dev
- **What:** Apply the Phase 2 picks, delete `TreeForm::Classic`, `--tree-form` and any unpicked `--woods` arms (plus the foliage-normal arm if rejected), re-pin `outdoor` / forest determinism hashes and lavapipe goldens, and lower `scripts/budgets.json` flag count.
- **Files touched:** `apps/flythrough/src/trees.rs`, `apps/flythrough/src/trees/`, `apps/flythrough/src/cli/`, `apps/flythrough/tests/determinism.rs`, `apps/flythrough/tests/planted/`, `apps/flythrough/tests/goldens/`, `docs/flythrough.md`, `docs/nfr.md`, `scripts/budgets.json`, `docs/plans/logs/0159.md`
- **Done when:** `TreeForm` and `--tree-form` are gone (`check-budgets.mjs` cap lowered by `>= 1` flag); cross-platform determinism vectors and `gpu_outdoor_golden` (`< 8 s` on lavapipe) pass on the grown default; RTX 3080 and RADV RENOIR forest startup, VRAM (§3) and frame (§2) readings are recorded in `docs/nfr.md`; and workspace gate + `ci-cheap.mjs` (20/20) exit 0.

## Data shapes

```wgsl
// illustrative: per-material foliage smooth-normal style bit in hit.wgsl
let smooth_foliage = (material_style(h.material) & STYLE_SMOOTH_NORMAL) != 0u;
```

## Budgets

- **`docs/nfr.md` §2 Primary rays (`<= 3.0 ms` RTX Floor), §3 Memory & §7 Startup (`< 3.0 s`):** `--woods sizes` already builds in `611.5 ms` on 4 threads (Plan 0150) and holds `53.9 MB` RAM (`docs/nfr.md` §3). Phase 1 measures foliage smooth-normal delta via RTX ABBA (`<= 0.15 ms` Floor `gpu:hit`, or gated to `Rich`'s `6.0 ms` budget if higher), and Phase 3 logs RTX + RENOIR Portable forest cells.

## Risks & open questions

- **Soak and golden tests assuming `Classic` tree positions at `seed 1`:** `gpu_outdoor`, `gpu_wobble` and `determinism.rs` tests using default `--source outdoor` trees must be audited and re-pinned cleanly in Phase 3 without loosening stability bars.

## What this plan does NOT do

- Does not add tall grass blades, flowers or wind (that is Plan 0127).
- Does not add fungal giant-mushroom regions (`docs/backlog/next-up.md`, separate content slice).

## What this removes

- Removes `TreeForm::Classic`, `build_tree` classic procedural cylinders/spheres, `--tree-form`, unpicked `--woods` variants (`first` / whichever loses), and any unpicked Phase 1 exploration arm.

**Knob growth:** `-1` to `-2` flags (`--tree-form` removed), `+0` render settings rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields.

## Amendments

| date | who | phase | what changed |
|---|---|---|---|

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Per-crown shade variation and foliage smooth-normal trial arm | dev | not started |
| 2: Owner window on `sizes` vs `biomes` and rounded foliage clumps | human | not started |
| 3: Make grown forest the default, remove `TreeForm::Classic` and re-pin vectors | dev | not started |

### Notes

### Close triggers

- **Public API changed:** none in `crates/*` (`apps/flythrough` CLI drops `--tree-form`)
- **Budget readings:** `docs/nfr.md` §2, §3, §5 and §7 grown-forest default readings on RTX 3080 and RADV RENOIR
- **Tip check:** pending
- **Outstanding `human` phases:** Phase 2

## Followups
