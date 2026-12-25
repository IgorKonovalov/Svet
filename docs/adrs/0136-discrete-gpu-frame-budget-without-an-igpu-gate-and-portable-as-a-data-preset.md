# ADR-0136: Discrete GPU frame budget without an iGPU gate, and Portable as a data preset

> **Status:** accepted 2026-12-25
> **Date:** 2026-12-25
> **Related plan(s):** [Plan 0190](../plans/done/0190-lossless-render-and-wgsl-speed-and-safety.md)

## Context

`docs/nfr.md` §1–§2 held the dev laptop's integrated AMD Cezanne GPU (`RADV RENOIR`, Radeon Vega 8, ~2 TFLOPS sharing ~40 GB/s DDR4 with 16 streaming CPU threads) as a `33.3 ms` 720p slow-adapter stand-in and required a post-merge RADV batch and `Portable` live-window arm on every render plan. Because 3D voxel ray marching, baked-store lookups, spatial-temporal denoising and FSR 2 are memory-bandwidth bound, `RENOIR` has roughly one-fifth the memory bandwidth of the GTX 1660 discrete baseline (`192 GB/s`) and already misses `33.3 ms` on settled outdoor forest (`39.05 ms`), while accumulating nine unrun post-merge night-batch debts.

Supporting that `33.3 ms` iGPU bar also added dedicated shader and pass complexity across all profiles: `sun_half.wgsl` and `Targets::sun_half` ([ADR-0122](0122-direct-sun-shadows-are-a-unified-3d-hierarchical-walk-with-sun-invariant-prefiltered-normals.md) Phase 2) add a `26th` frame pass, allocate a half-resolution target on every `Frame`, and occupy binding `6` of `shade.wgsl` right as upcoming M10 passes approach `SAMPLED_TEXTURES_NEEDED`. Meanwhile, [ADR-0130](0130-macos-on-metal-is-a-shipped-build-and-unsigned-tester-target-without-a-frame-time-gate.md) already established that unified-memory platforms outside the discrete baseline (macOS on Apple Silicon) compile and run without a frame-time gate, and local multi-window `svet-net` testing on an 8 GB dev GPU still benefits from a low-VRAM (`1.26 GiB` mirror), 720p settings preset.

## Decision

> Frame-time gates in `docs/nfr.md` apply to discrete baseline GPUs (`GTX 1660 / RX 5600` class, 6 GB VRAM, `Floor` 1080p `<= 16.6 ms`; dev reference RTX 3080 Laptop `Floor` and `Rich <= 16.6 ms`); integrated GPUs are not blocked by `svet-render` adapter selection (`--adapter RADV`, Apple Silicon Metal and handheld APUs continue to run), but carry **no frame-time gate**, **no RADV night-queue or close-batch obligation**, and **no `Portable`-only shader passes or shader branches**. `Profile::Portable` remains in `svet_render::Profile` strictly as a zero-branch `RenderSettings` data preset (`1280x720` hint, `r_full = 12`, `1.26 GiB` mirror budget, `bloom_levels = 0`, `light_cap = 4`, `lamp_bounce = false`, `WaterReflection::Sky`), amending [ADR-0122](0122-direct-sun-shadows-are-a-unified-3d-hierarchical-walk-with-sun-invariant-prefiltered-normals.md) to retire `sun_half.wgsl` and `Targets::sun_half`.

## Consequences

### Positive
- Retires `sun_half.wgsl`, `Targets::sun_half`, `sun_half_bind` and `shade.wgsl` binding `6`, reducing `FRAME_PASSES` by one, freeing VRAM and a sampled-texture binding across every profile, and keeping upcoming M10 shaders (`0180`, `0187`, `0036`) free of `Portable`-only reconstruction branches.
- Eliminates per-plan RADV RENOIR timing batches, the night queue, and `Portable` live-window arms across all open plans, cutting close and merge overhead immediately.
- Preserves `Profile::Portable` for 2–3 simultaneous local client windows during M9 multiplayer testing on an 8 GB GPU, Apple Silicon MacBooks ([ADR-0130](0130-macos-on-metal-is-a-shipped-build-and-unsigned-tester-target-without-a-frame-time-gate.md)), and modern LPDDR5 handhelds, while keeping `--adapter RADV` usable for occasional untimed Vulkan driver smoke checks.

### Negative
- Older DDR4 laptop iGPUs (Intel UHD/Iris Xe, AMD Vega) will run below 30 fps outdoors with no engine promise or tuning pass to rescue them.
- Without a routine RADV close batch, AMD/Wave64 driver regressions are not exercised automatically at every render close unless an untimed RADV smoke run is invoked when touching tricky SPIR-V or barrier paths.

## Alternatives considered

### Alternative A: Delete `Profile::Portable` from `svet_render::Profile` altogether
Rejected because removing the `Portable` data preset breaks existing `Profile` callers and leaves no built-in low-VRAM (`1.26 GiB` vs `3 GiB`) / 720p configuration for running multiple local multiplayer client windows on an 8 GB dev GPU or running on unified-memory MacBooks and handhelds.

### Alternative B: Block `wgpu::DeviceType::IntegratedGpu` at adapter selection
Rejected because `wgpu` reports every Apple Silicon Mac ([ADR-0130](0130-macos-on-metal-is-a-shipped-build-and-unsigned-tester-target-without-a-frame-time-gate.md)), Steam Deck, and modern unified-memory APU as `IntegratedGpu`, and blocking `--adapter RADV` would remove secondary-adapter multi-window testing and AMD Vulkan driver smoke checks on the dev machine.

### Alternative C: Keep the RENOIR `33.3 ms` gate and `Portable` shader branches
Rejected because `40 GB/s` shared DDR4 bandwidth already misses `33.3 ms` in settled forest and taxes every M10 look feature with extra passes, bindings, and night-queue bookkeeping.

## Outcome

- **2026-12-25 ([Plan 0190](../plans/done/0190-lossless-render-and-wgsl-speed-and-safety.md), `dc676432` / `3b7505b9`):** `sun_half.wgsl`, `Targets::sun_half`, `sun_half_bind`, `LIGHTING2_SUN_HALF_RES` and `shade.wgsl` binding `6` were removed (`PASSES` `23 -> 19`; `FRAME_PASSES` stayed `26` because `sun_half` was a second dispatch inside `"light"`), reclaiming `-921,600 B` on a bare `1280x720` `Frame` (`-0.23 MB` `Portable` 720p, `-0.52 MB` `Floor`/`Rich` 1080p, `-2.07 MB` `High` 1080p) while `Profile::Portable` runs the unified 3D sun walk with zero `Portable` shader branches.
