# 0221: Lavapipe gate consolidation and post-v0.104 NFR sweep

> **Status:** approved 2026-12-30
> **Created:** 2026-12-30
> **Milestone:** M4 / M7 / M10 in `docs/roadmap.md`
> **Related ADRs:** ADR-0055, ADR-0136, ADR-0142, ADR-0150
> **Runs:** after Plans 0218 and 0220

## TL;DR

We cut warm lavapipe `gate` wall time from `1,841.7 s` (`30 m 42 s`, `108` tests `> 10 s`) back under `docs/nfr.md` §7's `< 1,140 s` (`< 19 min`, `0` GPU tests `> 10 s`) budget with zero dropped assertions by sharing one `Device` and `Frame` per integration binary across 18 multi-test `svet-render` and `flythrough` GPU suites (`~60–80` fewer lavapipe LLVM pipeline compiles), trimming multi-frame gate loops in `gpu_rubble` and `gpu_water_waves` under `10 s` (keeping full-length wraps in `soak`), clearing every remaining `2026-12-30` soak baseline failure (`177/177` green), refreshing `.config/nextest.toml` `heavy-cpu`, and running one quiet exclusive RTX 3080 Laptop + Ryzen 9 5900HS benchmark sweep across `docs/nfr.md` §§2, 3, 4 and 7, first observable in `test-times.mjs` per-binary wall cuts and refreshed quiet NFR standings.

## Context & decision

Between `v0.100.0` and `v0.104.0`, `+158` new gate GPU tests (`436 -> 594` across `100` `gpu_*` binaries) pushed warm lavapipe `gate` from `1,109.8 s` to `1,841.7 s` (`+701.7 s` over `docs/nfr.md` §7's `1,140 s` ceiling, with `108` tests `> 10 s`; [`2026-12-30-v0104-deep-audit.md`](../reviews/2026-12-30-v0104-deep-audit.md) §3.2). Because nextest runs each `#[test]` in its own process (`lavapipe = { max-threads = 2 }`), binaries with 4–28 parameter or pose tests pay lavapipe's `~5–9 s` `Frame::new` LLVM shader compile over and over (`~550 s` of pure duplicate compiles), while `.config/nextest.toml` `heavy-cpu` has not been refreshed since `2026-12-14` and several `docs/nfr.md` §§2, 3, 4 and 7 standings still carry pre-`0190`/`0204`/`0212` `cde2e966` or `(loaded: indicative)` readings.

Building on [`Plan 0218`](done/0218-subvoxel-pool-race-froxel-rest-and-coalesced-passes.md)'s neutral `Frame::new` (`VolumetricQuality::Off`) and [`Plan 0220`](done/0220-small-residency-settle-device-lost-and-knob-cleanup.md)'s soak #6/#9 engine fixes, we consolidate same-resolution parameter/pose sub-tests onto one shared `Frame` per binary with a deterministic `reset_for_case` helper, trim `gpu_rubble`/`gpu_water_waves` gate frame counts while preserving long wraps in `soak`, clear all remaining soak drift (#1, #2, #3, #5, #10), audit quiet lavapipe `gate` with `test-times.mjs` so `0` GPU tests exceed `10 s`, and execute a single exclusive RTX 3080 + Ryzen 9 5900HS NFR refresh (recording `mountains --shot lake`'s `53.63 M`-quad Rich standing as an extreme-quad stress reading per owner ruling §5.3 #3). Rejected: lifting `lavapipe` `max-threads` past `2` on the 16-thread dev box (starves LLVM worker threads per process and increases per-test variance past `10 s`); deleting GPU sub-case assertions to save wall time (weakens regression coverage).

## Implementation phases

Each phase ships as one commit with one `**Owner skill:**` (`dev` or `human`). **Phase 1 is a
walking skeleton**, observable in a test or `flythrough`.

### Phase 1: Shared-`Frame` `gpu_*` test consolidation across `svet-render` and `flythrough`
- **Owner skill:** dev
- **What:** Share one `Device` and `Frame` per integration binary across 10 multi-test `svet-render::gpu_*` suites and 8 multi-pose `flythrough` golden / far-field suites, resetting temporal history, sky, clouds, weather, entities and settings deterministically between sub-cases with zero dropped assertions (`~60–80` fewer lavapipe `Frame::new` compiles).
- **Files touched:** `crates/svet-render/src/test_support.rs`, `crates/svet-render/tests/gpu_liquid.rs`, `crates/svet-render/tests/gpu_night.rs`, `crates/svet-render/tests/gpu_liquid_coastal.rs`, `crates/svet-render/tests/gpu_far_skirt.rs`, `crates/svet-render/tests/gpu_weather.rs`, `crates/svet-render/tests/gpu_clouds.rs`, `crates/svet-render/tests/gpu_entities.rs`, `crates/svet-render/tests/gpu_water_waves.rs`, `crates/svet-render/tests/gpu_rubble.rs`, `crates/svet-render/tests/gpu_cache.rs`, `apps/flythrough/tests/gpu_clouds_golden.rs`, `apps/flythrough/tests/gpu_night_golden.rs`, `apps/flythrough/tests/gpu_weather_golden.rs`, `apps/flythrough/tests/gpu_weather2_golden.rs`, `apps/flythrough/tests/gpu_atoll_golden.rs`, `apps/flythrough/tests/gpu_nepal_golden.rs`, `apps/flythrough/tests/gpu_notre_dame.rs`, `apps/flythrough/tests/gpu_far_field/`.
- **Done when:** Every original sub-case assertion executes (`0` dropped or loosened assertions), running sub-cases in forward vs reverse order in `gpu_clouds` and `gpu_liquid` produces bit-identical pixel readbacks (proving complete state reset between cases), `gpu_clouds` bakes its `128^3` 3D cloud-noise volume once instead of `8` times, and combined lavapipe wall time across the 18 touched binaries drops by `>= 40%` (`>= 300 s` saved at `max-threads = 2`).

### Phase 2: Gate `< 10 s` rig trims, residual soak-drift cleanup, and quiet `< 1,140 s` lavapipe `gate` sweep
- **Owner skill:** dev
- **What:** Shrink `gpu_rubble` and `gpu_water_waves` gate frame loops under `10 s` (keeping full-length wraps in `soak`), clear residual `2026-12-30` soak golden/rig drift (`0` red soak tests), refresh `.config/nextest.toml` `heavy-cpu`, and run a quiet lavapipe `gate` + `test-times.mjs` sweep (`< 1,140 s`, `0` GPU tests `> 10 s`).
- **Files touched:** `crates/svet-render/tests/gpu_rubble.rs`, `crates/svet-render/tests/gpu_water_waves.rs`, `apps/flythrough/tests/gpu_loading.rs`, `apps/flythrough/tests/gpu_golden.rs`, `apps/flythrough/tests/gpu_still.rs`, `apps/flythrough/tests/gpu_shutdown.rs`, `apps/flythrough/tests/golden/far_field_default.png`, `apps/flythrough/tests/gpu_far_field/golden.rs`, `apps/flythrough/tests/gpu_outdoor/canopy.rs`, `apps/flythrough/tests/gpu_outdoor/bars.rs`, `apps/flythrough/tests/gpu_outdoor/far_return.rs`, `apps/flythrough/src/test_support/wobble.rs`, `apps/flythrough/tests/cpu/replay.rs`, `.config/nextest.toml`, `docs/backlog.md`, `docs/backlog/tooling-and-process.md`.
- **Done when:** Under `perf-lock.sh exclusive` with `SVET_REQUIRE_SOFTWARE_ADAPTER=1`: (a) warm lavapipe `cargo nextest run --workspace --profile gate --status-level pass` completes in `< 1,140 s` (`< 19 min`, `docs/nfr.md` §7) and `node scripts/test-times.mjs <log> --over 10` reports `0` GPU tests over `10.0 s`; (b) `node scripts/check-test-tiers.mjs` exits `0` with heavy CPU worldgen/physics suites serialized in `heavy-cpu`; (c) all `9` previously failing `2026-12-30` soak baseline tests pass on lavapipe, retiring the soak baseline exclusion list in `docs/backlog.md`.

### Phase 3: Exclusive quiet post-`v0.104.0` RTX 3080 + Ryzen 9 5900HS NFR §2/§3/§4/§7 standings sweep
- **Owner skill:** dev
- **What:** Run one exclusive quiet RTX 3080 Laptop + Ryzen 9 5900HS benchmark sweep across `docs/nfr.md` §§2, 3, 4 and 7 to replace stale `cde2e966` and loaded standings, measure warm `cave` `ShaderCache` first-frame and 1080p `--path` `> 33.3 ms/min`, and record `mountains --shot lake` (`53.6M` quads) as a Rich stress reading.
- **Files touched:** `docs/nfr.md`, `docs/nfr/02-frame-budget.md`, `docs/nfr/03-memory.md`, `docs/nfr/04-edits.md`, `docs/nfr/07-startup-and-build.md`, `docs/plans/logs/0221.md`.
- **Done when:** Under `perf-lock.sh exclusive` with unlocked CPU boost (`scaling_max_freq > 3301000` verified) on RTX 3080 Laptop + Ryzen 9 5900HS: (a) `docs/nfr.md` §2 updates settled 5-level `Floor`/`Rich` 1080p GPU p50, forest in-view landed & submits fed, quiet evicting cave glide `light place` p99, bake outbox / books shadow sizes, 1080p `--path` `> 33.3 ms/min` (`cave`, `castle`, `outdoor`, `ruins`), and labels `mountains --shot lake` (`53.63 M` live quads) as an extreme-quad stress reading per §5.3 #3; (b) §4 updates quiet `svet-world --bench edits` (`with_ragged` 100 `r = 1 m` carves) and rotated `16^3` `Op::CarveBody` split; (c) §7 updates warm `cave` `ShaderCache` time-to-first-frame and warm lavapipe `gate` wall time, with raw runs logged in `docs/plans/logs/0221.md` and `node scripts/check-nfr-words.mjs` exiting `0`.

## Data shapes

```rust
// illustrative: crates/svet-render/src/test_support.rs
/// Resets a shared test `Frame` to deterministic initial state between sub-cases in one binary
/// without destroying compiled `Pipelines` or baked 3D cloud-noise LUTs.
pub fn reset_frame_for_case(frame: &mut Frame) {
    frame.apply_settings(&RenderSettings::default());
    frame.set_sky(None);
    frame.set_media(&[]);
    frame.set_lights(&[]);
    frame.reset_history();
}
```

## Budgets

- **Warm lavapipe `gate` wall time (`docs/nfr.md` §7, AMD Ryzen 9 5900HS):** Drops from `1,841.7 s` (`108` tests `> 10 s`) to `< 1,140 s` (`< 19 min`, expected `920–1,080 s`) with `0` GPU tests `> 10.0 s` (`max-threads = 2`, quiet exclusive perf lock).
- **Refreshed discrete GPU & CPU standings (`docs/nfr.md` §§2, 3, 4, 7, RTX 3080 Laptop + Ryzen 9 5900HS):** Replaces loaded/pre-`v0.104.0` figures with quiet unlocked-boost readings while keeping `docs/nfr.md <= 5,500` words.

## Risks & open questions

- **Hidden state bleed across sub-cases sharing a `Frame`:** Any unreset field (`Exposure` adaptation state, `froxel` `time_bits`, `water_wave` heightfield, `rubble` chip ring, `LightHooks`, `frame_index`) can make sub-case `K` depend on sub-case `K - 1`. Route every shared-`Frame` suite through a single `reset_frame_for_case` helper that restores `Exposure` (`EX_RESET`), `frame_index = 0`, `restore_initial` on media/waves/rubble/weather, and prove order-independence by running `gpu_clouds` and `gpu_liquid` sub-cases in reverse order in Phase 1.
- **Consolidated binary crossing `10 s` on lavapipe:** Grouping 16 sub-cases into a single `#[test]` could push that single `#[test]` over `10.0 s` even though total binary wall time fell from `90 s` to `14 s`! Group sub-cases into `2–3` balanced `#[test]` functions (`~5–8 s` each on lavapipe) whenever a single combined function would exceed `8.5 s`, so every `#[test]` stays strictly `< 10.0 s` under `test-times.mjs --over 10`.
- **Thermal / `scaling_max_freq` cap (`3.30 GHz` trap) during Phase 2 & 3 sweeps:** Verify `/sys/devices/system/cpu/cpu0/cpufreq/scaling_max_freq` reads unlocked boost (`> 4,000,000`) and machine load `< 0.5` before starting both the lavapipe `gate` timing run and the RTX 3080 NFR sweep.

## What this plan does NOT do

- Does not change production rendering algorithms, `MeshPool` quad generation (`mountains` porous far-quad reduction remains in `docs/backlog/performance-and-frame.md`), or CI's `ci` parallel nextest profile.
- Does not weaken, skip or delete any existing GPU or CPU test claim.

## What this removes

- Removes `~60–80` redundant per-test `Frame::new` lavapipe pipeline compilations across 18 GPU test binaries, stale pre-`0188`/`0194`/`0205` soak expectations (`far_field_default.png`, `golden.rs:239`, `canopy.rs:153`, `wobble.rs:58`, `replay.rs:455`), the `2026-12-30` soak exclusion list in `docs/backlog.md`, and stale `cde2e966` / `(loaded: indicative)` placeholders on swept `docs/nfr.md` rows.

**Knob growth:** none (`+0` `flythrough` flags, `+0` `RenderSettings` rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Shared-`Frame` `gpu_*` test consolidation across `svet-render` and `flythrough` | dev | not started |
| 2: Gate `< 10 s` rig trims, residual soak-drift cleanup, and quiet `< 1,140 s` lavapipe `gate` sweep | dev | not started |
| 3: Exclusive quiet post-`v0.104.0` RTX 3080 + Ryzen 9 5900HS NFR §2/§3/§4/§7 standings sweep | dev | not started |

### Notes

### Close triggers

- **Public API changed:** none (`test_support::reset_frame_for_case` is `feature = "test-support"` only)
- **Budget readings:** `docs/nfr.md` §§2, 3, 4, 7 (warm lavapipe `gate < 1,140 s` with `0` GPU tests `> 10 s`, plus quiet unlocked RTX 3080 Laptop + Ryzen 9 5900HS NFR refresh) in `docs/plans/logs/0221.md`
- **Tip check:** pending
- **Outstanding `human` phases:** none

## Followups
