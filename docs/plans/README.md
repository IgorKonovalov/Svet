# Plans index

The one-minute "what's in flight" view. Read this first each session instead of re-deriving
state from `git log`. Closed plans are in [`done/`](done/); this file does not list them.

The engine was `voxel-engine`, with crates `vxe-*`, variables `VXE_*` and the WIT package
`vxe:logic`, until Plan 0087 renamed it `svet` (v0.73.0); records from before keep those names,
and `vxe-<x>` reads as `svet-<x>`.

**Next free number: 0228.** ADRs are a separate sequence: [`../adrs/README.md`](../adrs/README.md).

## Active roster

<!-- roster:begin cap=320 -->
| Plan | Title | Status | Live constraint |
|------|-------|--------|-----------------|
| [0214](0214-showcase-cavern-translucent-emission-and-cave-water.md) | Showcase cavern, translucent emission and cave water | approved 12-30 | M10. Beer-Lambert `TRANSLUCENT` self-emission, `sky_vis`-gated cave water & integer pale-limestone Showcase Cavern 2.0. +0 knobs. |
| [0215](0215-diegetic-spatial-audio-foley-and-cc0-thunder.md) | Diegetic spatial audio, foley and CC0 thunder | approved 12-30 | M6/M10, ADR-0151 (proposed). Hydrophone filter, consumer thunder PCM + CC0 clips, portal ambience, footsteps & contact foley. +0 knobs. |
| [0217](0217-orographic-cloud-seas-skirt-shadows-and-cirrus.md) | Orographic cloud seas, skirt shadows and cirrus | approved 12-30 | M10, ADR-0030/ADR-0142. `skirt_rings` valley cloud seas & ridge uplift, `cloud_bsm` + `>4 km` skirt shadows, `sky_aerial` haze & cirrus. +0 knobs. |
| [0221](0221-lavapipe-gate-consolidation-and-post-v0104-nfr-sweep.md) | Lavapipe gate consolidation and post-v0.104 NFR sweep | approved 12-30 | M4/M7/M10. After 0218 & 0220: shared-`Frame` `gpu_*` suites, `< 10 s` gate trims + soak clear (`gate < 1,140 s`), `heavy-cpu` refresh & quiet NFR sweep. +0 knobs. |
| [0227](0227-castle-courtyard-cypresses-marble-braziers-and-hearth-firelight.md) | Castle courtyard cypresses, marble braziers and hearth firelight | approved 12-31 | M10, BUG-0002. Fluted evergreen cypresses, octagonal white-marble braziers, `2000 K` hearth firelight & castle `NightTint`. +0 knobs. |
<!-- roster:end -->

## Sequence

Current post-`v0.105.0` order as of 2026-12-31 (closed plans live in [`done/`](done/); **`v0.105.0`** shipped [`0110`](done/0110-the-math-hot-paths-measured-then-cut-shader-math-f16-and-the-integer-root.md), [`0174`](done/0174-sub-voxel-foliage-fringes-hanging-vines-and-crown-wind.md), [`0216`](done/0216-read-only-chunk-handle-and-streaming-clip-retention.md), [`0218`](done/0218-subvoxel-pool-race-froxel-rest-and-coalesced-passes.md), [`0219`](done/0219-zero-alloc-physics-narrowphase-and-indexed-wake.md), [`0220`](done/0220-small-residency-settle-device-lost-and-knob-cleanup.md), [`0222`](done/0222-notre-dame-facade-relief-ashlar-and-site.md)–[`0224`](done/0224-notre-dame-glass-optics-day-bounce-and-uplights.md), [`0225`](done/0225-lean-bug-ledger-cli-and-seed-corpus.md), [`0226`](done/0226-consumer-lifecycle-enclosed-profiles-and-api-ergonomics.md), and the [`2026-12-30-v0104-deep-audit.md`](../reviews/2026-12-30-v0104-deep-audit.md) §5.1 P0/P1 chores). **`v0.106.0`** follows with [`0221`](0221-lavapipe-gate-consolidation-and-post-v0104-nfr-sweep.md), [`0227`](0227-castle-courtyard-cypresses-marble-braziers-and-hearth-firelight.md), [`0214`](0214-showcase-cavern-translucent-emission-and-cave-water.md), [`0215`](0215-diegetic-spatial-audio-foley-and-cc0-thunder.md) and [`0217`](0217-orographic-cloud-seas-skirt-shadows-and-cirrus.md). Plans sharing WGSL shaders, `RenderSettings` or the GPU perf lock serialize on the GPU track while headless CPU and audio tracks run concurrently:

1. **`v0.106.0` Wave — Gate Consolidation, Castle Firelight, Atmosphere, Caverns & Diegetic Audio:**
   - **Gate, NFR Sweep & Castle Courtyard Look:** [`0221`](0221-lavapipe-gate-consolidation-and-post-v0104-nfr-sweep.md) (shared-`Frame` `gpu_*` consolidation, `< 10 s` gate trims + `0`-red soak clear restoring lavapipe `gate < 1,140 s`, and quiet exclusive RTX/Ryzen NFR sweep including deferred `0224` Notre-Dame standings) and [`0227`](0227-castle-courtyard-cypresses-marble-braziers-and-hearth-firelight.md) (fluted evergreen cypresses, octagonal white-marble braziers, `2000 K` hearth firelight & castle `NightTint`).
   - **GPU Look & Atmosphere:** [`0214`](0214-showcase-cavern-translucent-emission-and-cave-water.md) (Beer-Lambert `TRANSLUCENT` self-emission, `sky_vis`-gated cave water & Showcase Cavern 2.0) and [`0217`](0217-orographic-cloud-seas-skirt-shadows-and-cirrus.md) (Clouds 2: `skirt_rings` valley cloud seas, `cloud_bsm` + `> 4 km` skirt shadows, `sky_aerial` haze & cirrus).
   - **Spatial Audio & Foley (parallel):** [`0215`](0215-diegetic-spatial-audio-foley-and-cc0-thunder.md) (submerged hydrophone filter, portal/surf/bioacoustic emitters, material footsteps, `ContactEvent`/`EditResult` foley & CC0 sample-based thunder, [ADR-0151](../adrs/0151-diegetic-spatial-audio-submerged-hydrophone-filter-and-consumer-thunder-samples.md)).

## Conventions

- One plan per milestone slice, numbered when drafted, never reserved ahead.
- A row carries at most two sentences of live constraint. What landed and why belongs in the
  plan file.
- A closed plan leaves this file; `done/` records it.
- One sequence, replaced when the order changes. The next free number is a number.
- The file stays under 2,000 words (owner, 2026-12-04).
