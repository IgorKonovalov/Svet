# 0158: Settings split and expired-arm removal

> **Status:** approved, 2026-12-19
> **Created:** 2026-12-19
> **Milestone:** M7 in `docs/roadmap.md`
> **Related ADRs:** ADR-0055, ADR-0057, ADR-0058
> **Runs:** Tools lane right after 2026-12-22 (and after Plan 0156 retires sun-term settings), ahead of Plan 0073

## TL;DR

Remove `EntityLight::Own` and every unpicked render arm expiring after `2026-12-22` (including `HistoryKill::Gradient` + `gradient.wgsl`, `Penumbra::Approach`, `SkyNormal::Face`, `ShadowWalk::Full`, `StoreRead::Normal`, `LightWeights::Face`, `YoungFilter::Edges` and seven off-default `lighting.*` debug rows), unify `Lighting` on one default, and separate consumer-shipped `RenderSettings` from test/debug hooks so `scripts/budgets.json` drops by `~15+` rows ahead of [Plan 0073](0073-a-settings-menu-and-file-for-the-fly-through-and-the-tester.md).

## Context & decision

Today `scripts/budgets.json` sits at `84 / 84` settings rows and `31 / 31` `Lighting` fields, `Lighting::default()` and `flythrough`'s `default_lighting()` maintain two defaults, and `RenderSettings` mixes consumer quality fields with single-experiment levers whose `2026-12-22` sunset date was set in the `2026-12-15` weekly review. Pruning expired arms first and splitting remaining diagnostic hooks into a non-profile `debug` surface ensures Plan 0073's `settings.toml` serialises only durable consumer settings while keeping `EntitySunShadow::Off` as the permanent slow-adapter switch.

- **Rejected:** serialising expired exploration knobs into `settings.toml` in Plan 0073 first (every later removal would emit config warnings on user machines).
- **Rejected:** removing `EntitySunShadow::Off` or `Profile::Performance` (both explicitly kept by owner rulings on `2026-12-13` and `2026-12-15`).

## Implementation phases

### Phase 1: Remove `EntityLight::Own` and expired `sky_light` / `frame` arms
- **Owner skill:** dev
- **What:** Delete `EntityLight::Own`, `Penumbra::Approach`, `SkyNormal::Face`, `ShadowWalk::Full`, `StoreRead::Normal`, `LightWeights::Face`, `YoungFilter::Edges`, and `HistoryKill::Gradient` (with `P_GRADIENT`, `gradient.wgsl`, strata target and `--history`), plus any `KeyFar`/`FarSunStep` remnants not already removed by Plan 0156, and re-bless `mode_banner.png`.
- **Files touched:** `crates/svet-render/src/frame/settings.rs`, `crates/svet-render/src/frame/settings/sky_light.rs`, `crates/svet-render/src/frame/pipelines.rs`, `crates/svet-render/src/frame/targets.rs`, `crates/svet-render/src/shaders/gradient.wgsl`, `crates/svet-render/src/shaders/temporal.wgsl`, `crates/svet-render/src/shaders/atrous.wgsl`, `apps/flythrough/src/cli/`, `apps/flythrough/tests/goldens/mode_banner.png`
- **Done when:** `gradient.wgsl` and `P_GRADIENT` are deleted (`gpu_frame` and `gpu_hud_golden` pass on lavapipe in `< 7 s`, with `mode_banner.png` re-blessed and zero other goldens changed), and every removed CLI flag is rejected by `flythrough` argument tests (`< 1 s`).

### Phase 2: Replace off-default `lighting.*` debug rows with constants and unify `Lighting::default`
- **Owner skill:** dev
- **What:** Turn the seven expired single-value `lighting.*` rows (`light_history_far`, `sky_rays`, `sky_history`, `key_history`, `candidates`, `sky_bounce`, `column_wait`) into module constants, unify `Lighting::default()` with `Floor`'s shipped values, and isolate remaining diagnostic hooks outside `PROFILE_PICKS` and `docs/consumer-guide.md`.
- **Files touched:** `crates/svet-render/src/settings.rs`, `crates/svet-render/src/settings/fields.rs`, `crates/svet-render/src/settings/picks.rs`, `crates/svet-render/src/frame/settings.rs`, `apps/flythrough/src/scene.rs`, `docs/consumer-guide.md`, `docs/flythrough.md`, `scripts/budgets.json`
- **Done when:** `Lighting::default()` equals `RenderSettings::profile(Profile::Floor).lighting` (`settings::tests`, `< 1 s`); `EntitySunShadow::Off` and `Profile::Performance` remain intact; `scripts/budgets.json` `base` and `cap` are lowered by the exact removed counts (preserving approved open-plan headroom for `0146`, `0127` and `0174`); and `node scripts/ci-cheap.mjs` + `gpu_golden` (`< 8 s` on lavapipe) exit 0 with zero golden diffs.

## Data shapes

```rust
// illustrative: unified consumer RenderSettings with one Lighting::default()
assert_eq!(Lighting::default(), RenderSettings::profile(Profile::Floor).lighting);
```

## Budgets

- **`docs/nfr.md` §3 Memory & §7 Startup:** Deleting the `HistoryKill::Gradient` strata target and `P_GRADIENT` saves one internal screen target and one compute pipeline definition (`+0` ms frame cost, `0` golden changes outside `mode_banner.png`).

## Risks & open questions

- **Ordering with Plan 0156:** If Plan 0158 runs before Plan 0156 merges, leave `KeyFar::Column` (the current default) alone while still deleting `KeyFar::Baked`, `KeyFarMix::Blend`, `KeyCover::Ray` and `FarSunStep::Disc`; if after Plan 0156, verify all five are already gone.
- **White-box tests setting expired fields:** Delete tests that only exercised a removed arm (e.g. `HistoryKill::Gradient`), and migrate tests of live mechanisms that incidentally overrode `Lighting::default()` onto the unified default.

## What this plan does NOT do

- Does not add TOML config loading or `--config` (that is Plan 0073, directly unblocked by this plan).
- Does not change any default profile's rendered pixels (`gpu_golden` and `gpu_outdoor_golden` stay byte-identical).

## What this removes

- Removes `EntityLight::Own`, `Penumbra::Approach`, `SkyNormal::Face`, `ShadowWalk::Full`, `StoreRead::Normal`, `LightWeights::Face`, `YoungFilter::Edges`, `HistoryKill::Gradient`, `gradient.wgsl`, `P_GRADIENT`, the strata target, `light_history_far`, `sky_rays`, `sky_history`, `key_history`, `candidates`, `sky_bounce`, `column_wait`, their CLI flags, and the duplicate `default_lighting()` override.

**Knob growth:** `-12` to `-16` flags, `-14` to `-18` render settings rows, `-14` to `-18` `Lighting` fields, `+0` `AutoExposure` fields (`scripts/budgets.json` caps lowered to match at close).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Remove `EntityLight::Own` and expired `sky_light` / `frame` arms | dev | not started |
| 2: Replace off-default `lighting.*` debug rows with constants and unify `Lighting::default` | dev | not started |

### Notes

### Close triggers

- **Public API changed:** `svet_render::settings` (`Lighting` and `RenderSettings` expired fields/enums removed; `Lighting::default()` unified with `Floor`)
- **Budget readings:** `scripts/loc.mjs` and `scripts/check-budgets.mjs` net reductions logged in `docs/plans/logs/0158.md`
- **Tip check:** pending
- **Outstanding `human` phases:** none

## Followups
