# 0215: Diegetic spatial audio, foley and CC0 thunder

> **Status:** approved 2026-12-30
> **Created:** 2026-12-30
> **Milestone:** M6 / M10 in `docs/roadmap.md`
> **Related ADRs:** ADR-0006, ADR-0015, ADR-0021, ADR-0127, ADR-0134, ADR-0135, ADR-0145, ADR-0151

## TL;DR

We extend `crates/svet-audio` (keeping it zero-codec and asset-free on `crates.io` per [ADR-0151](../adrs/0151-diegetic-spatial-audio-submerged-hydrophone-filter-and-consumer-thunder-samples.md)) with a zero-allocation callback submerged hydrophone filter and a consumer-supplied `Arc<[Sound]>` thunder PCM sample bank with automatic procedural fallback, then wire full diegetic world audio in `apps/flythrough --audio`: `<= 300 KiB` of verified CC0 thunder recordings decoded once at startup, `LIQUID` dive/breach splashes + underwater muffling, `Acoustics`-probed doorway/portal outdoor emitters (`--source beach` breaking surf & swash, cascades, `ThermalEmitter` crackling fire, and day birdsong crossfading to night crickets ducked by `StormSample` rain/squalls), material-aware footsteps/wading, and impulse-scaled `ContactEvent` + `EditResult` foley, first observable in `svet-audio` unit tests and `flythrough --audio`.

## Context & decision

`crates/svet-audio` already delivers HRTF spatialization, `World::trace_materials` occlusion, early reflections and dual-FDN late reverb (`0.468 ms` for 32 turning voices + `WeatherSynth`, `docs/nfr.md` §9), yet `apps/flythrough/src/audio.rs` still plays only manual `H`/`J`/`T` test tones and procedural storm beds while underwater transitions, coastal surf, doorways, footsteps and rigid-body collisions remain silent.

Per [ADR-0151](../adrs/0151-diegetic-spatial-audio-submerged-hydrophone-filter-and-consumer-thunder-samples.md), `crates/svet-audio` stays free of codecs and bundled audio files (`Command::SetSubmerged(f32)` and `Command::SetThunderSamples(Arc<[Sound]>)` on existing `svet_audio::Command`, retiring replaced sample banks via `Recycler` off the device thread), while `apps/flythrough` decodes `4–6` compressed CC0 thunder clips at `--audio` startup and drives client-only portal voices, footsteps and `ContactEvent` / `EditResult` foley outside `svet-world` and `OpLog`.

### Recommended choices taken (for owner morning review)
- **Zero new `crates/svet-audio` dependencies or public root types:** add `SetSubmerged(f32)` and `SetThunderSamples(Arc<[Sound]>)` variants to `svet_audio::Command` (plus `Mixer` methods) so `scripts/check-surface.mjs` and `crates.io` packaging stay minimal and codec-free.
- **CC0 thunder compression format in `apps/flythrough`:** mono `24/48 kHz` 4-bit IMA-ADPCM (`~80 lines` pure Rust, zero external crates, `<= 300 KiB` for `5` close-crack / mid-peal / distant-rumble clips) with full URL/author/CC0 provenance in `apps/flythrough/assets/audio/SOURCES.md` and `dist/README-TESTER.txt`.
- **Automatic activation (`+0` knobs):** enabling existing `--audio` activates all diegetic spatial layers automatically (`0` new CLI flags or `RenderSettings` rows), bounded to a reserved `16`-slot foley/ambience budget out of `Mixer`'s `64` voices so primary emitters never starve.

## Implementation phases

Each phase ships as one commit with one `**Owner skill:**` (`dev` or `human`). **Phase 1 is a
walking skeleton**, observable in a test or `flythrough`.

### Phase 1: Submerged hydrophone filter and consumer thunder PCM bank in `svet-audio`
- **Owner skill:** dev
- **What:** Add zero-alloc smoothed `Command::SetSubmerged(f32)` (~520 Hz stereo 2-pole low-pass + underwater direct/FDN balance) and `Command::SetThunderSamples(Arc<[Sound]>)` (`Recycler`-retired) to `svet-audio::Mixer` and `ThunderBank`, playing distance-banded mono samples with `dist / 343 m/s` delay, pitch variation, air low-pass and procedural fallback.
- **Files touched:** `crates/svet-audio/src/command.rs`, `crates/svet-audio/src/mixer/mod.rs`, `crates/svet-audio/src/mixer/render.rs`, `crates/svet-audio/src/weather.rs`, `crates/svet-audio/src/weather/thunder.rs`, `crates/svet-audio/tests/mixer.rs`.
- **Done when:** In `crates/svet-audio/tests/mixer.rs`, setting `submerged = 1.0` cuts `> 2 kHz` RMS energy by `>= 18 dB` vs `0.0` while preserving `< 350 Hz` energy within `3 dB` with `0` click discontinuity across a `256`-frame ramp (`flush()` settles to exact `0.0`); supplying a `3`-clip `Arc<[Sound]>` bank routes close (`< 450 m`), mid (`450..1800 m`) and far (`> 1800 m`) `ThunderStrike`s to the matching clip delayed to within `1` block of `distance_m / 343.0 s` (`empty` bank falls back identically to procedural thunder; replaced `Arc` drops on `recycle()`, never during `render()`).

### Phase 2: Zero-dependency CC0 thunder bank and submerged splash wiring in `flythrough`
- **Owner skill:** dev
- **What:** Pack `4–6` verified CC0 mono thunder clips (`<= 300 KiB` IMA-ADPCM in `apps/flythrough/assets/audio/` with `SOURCES.md` and `dist/README-TESTER.txt` provenance), decode them into `Arc<[Sound]>` at `--audio` startup, and drive `Mixer::set_submerged` plus dive/breach splash voices when the camera crosses `LIQUID`.
- **Files touched:** `apps/flythrough/assets/audio/SOURCES.md`, `apps/flythrough/assets/audio/*.adpcm`, `apps/flythrough/src/audio/mod.rs`, `apps/flythrough/src/audio/adpcm.rs`, `apps/flythrough/src/run/frame.rs`, `dist/README-TESTER.txt`.
- **Done when:** Unit tests in `apps/flythrough` verify total packed `.adpcm` size `<= 307,200 B`, deterministic bit-exact ADPCM decode (`0` `NaN`/clipping, finite peak `<= 1.0`) and bounds-checked rejection of truncated headers without panicking; crossing camera altitude below/above a `LIQUID` voxel transitions `submerged` smoothly `0.0 <-> 1.0` and emits exactly one breach/dive splash voice per crossing (debounced against wave-crest bobbing).

### Phase 3: Portal-occluded outdoor, coastal surf, fire and storm-ducked bioacoustic emitters
- **Owner skill:** dev
- **What:** Spawn virtual world-positioned outdoor emitters in `apps/flythrough/src/audio/` — `--source beach` breaking surf/swash, cascade water, `ThermalEmitter` crackling fire, and sun-elevation day birdsong crossfading to night crickets ducked by `StormSample` rain/squalls — routed through `Acoustics` so doorways and caves muffle outside sound directionally.
- **Files touched:** `apps/flythrough/src/audio/mod.rs`, `apps/flythrough/src/audio/ambience.rs`, `apps/flythrough/src/audio/synth.rs`, `apps/flythrough/src/run/frame.rs`.
- **Done when:** Headless audio-driver tests verify: (a) daytime (`12:00`) clear outdoor sun activates birdsong (`gain > 0.25`, crickets `0.0`), nighttime (`23:00`) crossfades to crickets (`gain > 0.25`, birdsong `0.0`), and `StormSample` (`rain_intensity >= 0.6` or `wind_mps >= 14.0`) ducks bioacoustics `< 0.03` then restores them once rain clears; (b) stepping from open air `8 m` inside a stone room with one open doorway drops occluded wall-side outdoor emitters `>= 12 dB` below the doorway-aligned emitter via `Acoustics`; (c) `--source beach` places active shoreline surf voices along nearby liquid-to-ground transitions and `ThermalEmitter` plumes spawn positional fire crackle.

### Phase 4: Material footsteps, `ContactEvent` / `EditResult` foley and audio bench
- **Owner skill:** dev
- **What:** Trigger `CharacterController` ground-material footsteps and shallow-water wading splashes, map priority-capped `BodyWorld::drain_contact_events` and `EditResult` carves to client-only wood/stone/metallic impact, scrape and fracture synthesis without touching `OpLog` hashes, and record `svet-audio` callback bench readings in `docs/nfr.md` §9.
- **Files touched:** `apps/flythrough/src/audio/foley.rs`, `apps/flythrough/src/audio/mod.rs`, `apps/flythrough/src/run/frame.rs`, `crates/svet-audio/benches/mixer.rs`, `docs/nfr.md`, `docs/nfr/09-audio.md`, `docs/plans/logs/0215.md`.
- **Done when:** Walking `CharacterController` over stone vs grass/foliage vs shallow `LIQUID` triggers distinct spectral centroid footstep/wading grains at stride cadence (`0` triggers while airborne or free-flying); feeding `128` simultaneous `ContactEvent`s in one tick spawns `<= 6` highest-impulse foley voices (`0` primary ambience eviction) and leaves `apps/flythrough/tests/cpu/determinism.rs` world/`OpLog` hashes unchanged; `cargo bench -p svet-audio --bench mixer` (`ADR-0020` aligned, Ryzen 9 5900HS exclusive) holds `32` turning HRTF voices + active sample `ThunderBank` + submerged hydrophone filter `<= 1.0 ms` per `256`-frame block (`WeatherSynth + hydrophone` delta `<= 0.08 ms`).

### Phase 5: Owner listening window across storm, beach, indoor portals and underwater
- **Owner skill:** human
- **What:** Run a Linux `--audio` window session across `ruins` storm thunder, `beach` surf + submerged dive hydrophone transition, `castle` doorway portal occlusion with `ThermalEmitter` fire and masonry footsteps, and physics prop fracture/clatter foley.
- **Files touched:** `docs/plans/logs/0215.md`.
- **Done when:** Owner signs off in-window on CC0 thunder weight, propagation delay and canyon reverb tail, natural `--source beach` surf + underwater hydrophone low-pass and surface-breach splash, directional doorway muffling + indoor footsteps/fire in `castle`, day/night bioacoustic storm ducking, and crisp non-spammy rigid-body collision foley.

## Data shapes

```rust
// illustrative: crates/svet-audio/src/command.rs
pub enum Command {
    // ... existing variants ...
    /// Smoothed `[0.0, 1.0]` listener submersion depth for the callback hydrophone filter.
    SetSubmerged(f32),
    /// Distance-ordered mono 48 kHz thunder clips (close -> far); empty falls back to procedural.
    SetThunderSamples(Arc<[Sound]>),
}
```

```rust
// illustrative: apps/flythrough/src/audio/foley.rs client-only priority budget
pub struct FoleyBudget {
    pub max_ambience_voices: usize, // 8 virtual portal / surf / fire / bio voices
    pub max_transient_voices: usize, // 8 footsteps + highest-impulse ContactEvent / EditResult grains
}
```

## Budgets

- **Audio callback (`docs/nfr.md` §9, Ryzen 9 5900HS release, `ADR-0020` 64-byte loop alignment, `perf-lock.sh exclusive`):** `32` turning HRTF voices + active `WeatherSynth` (2 overlapping sample-backed `ThunderStrike`s + storm + drips) + active `submerged` stereo 2-pole hydrophone filter must stay `<= 1.0 ms` per `256`-frame block (`0.468 ms` baseline; hydrophone + fractional sample tap expected `< +0.025 ms`, `0` callback heap allocs/deallocs). Measured via `cargo bench -p svet-audio --bench mixer`.
- **`Acoustics::update` (`docs/nfr.md` §9):** total active world + portal + foley voices remain `<= 32` (`Acoustics::update` `<= 1.1 ms`, `0.737 ms` baseline).
- **Audio RAM & repo asset weight (`docs/nfr.md` §9):** packed CC0 `.adpcm` files in `apps/flythrough/assets/audio/` `<= 300 KiB` total (`+0 B` in `crates/svet-audio` on `crates.io`); decoded mono `48 kHz` `Arc<[Sound]>` bank in `flythrough --audio` `<= 1.8 MiB` RAM (`0 B` when `--audio` is off).

## Risks & open questions

- **Off-callback `Arc<[Sound]>` deallocation:** If replacing or clearing the thunder bank dropped the last `Arc<[Sound]>` reference on the `cpal` audio thread, `free()` would run inside the real-time callback. `Mixer` routes replaced `Arc<[Sound]>` slices into its existing bounded `Recycler` ring (and drops active slot `Arc`s on slot completion via `Recycler` or retains one bank `Arc` on `ThunderBank` until replaced) so `render()` never calls the allocator.
- **Wave-crest submersion chatter:** Ocean waves bobbing across the camera eye plane on `--source beach` could spam splash one-shots every half second. Apply a `+-0.18 m` hysteresis band + `0.45 s` cooldown on splash triggers while driving `SetSubmerged` continuously over a `0.25 m` meniscus ramp.
- **CC0 license verification (`cargo deny` / distribution hygiene):** Every thunder clip in `apps/flythrough/assets/audio/` must come from an unambiguous CC0 1.0 / public-domain source recorded verbatim in `SOURCES.md` and `dist/README-TESTER.txt` (`scripts/check-publish-hygiene.mjs` unaffected because `apps/flythrough` is `publish = false`).

## What this plan does NOT do

- Does not move `Acoustics::update` onto a background worker thread (`Work off the render thread` in `docs/backlog/performance-and-frame.md`).
- Does not synthesize multi-second pre-collapse structural rock-groan / timber-creak creep warnings (tracked separately under `Pre-collapse structural creep` in `docs/backlog/world-and-streaming.md`).
- Does not add any audio codec dependency (`symphonia`, `hound`, `lewton`) to `Cargo.toml` or bundle audio assets inside `crates/svet-audio`.

## What this removes

- Replaces silent no-op underwater listener transitions and unspatialized test-only `apps/flythrough/src/audio.rs` wiring with modular `apps/flythrough/src/audio/{mod,adpcm,ambience,foley,synth}.rs` while preserving existing `H`/`J`/`T` diagnostic test triggers for manual acoustic debugging.

**Knob growth:** none (`+0` `flythrough` flags — reuses existing `--audio`; `+0` `RenderSettings` rows, `+0` `Lighting` fields, `+0` `AutoExposure` fields).

## Amendments

| date | who | phase | what changed |
|---|---|---|---|

## Implementation log

| phase | owner | state |
|---|---|---|
| 1: Submerged hydrophone filter and consumer thunder PCM bank in `svet-audio` | dev | not started |
| 2: Zero-dependency CC0 thunder bank and submerged splash wiring in `flythrough` | dev | not started |
| 3: Portal-occluded outdoor, coastal surf, fire and storm-ducked bioacoustic emitters | dev | not started |
| 4: Material footsteps, `ContactEvent` / `EditResult` foley and audio bench | dev | not started |
| 5: Owner listening window across storm, beach, indoor portals and underwater | human | not started |

### Notes

### Close triggers

- **Public API changed:** `svet_audio::Command::{SetSubmerged, SetThunderSamples}` and `svet_audio::Mixer::{set_submerged, set_thunder_samples}`
- **Budget readings:** `docs/nfr.md` §9 (`cargo bench -p svet-audio --bench mixer` 32 turning HRTF voices + sample `ThunderBank` + hydrophone filter, decoded RAM & `.adpcm` size) on Ryzen 9 5900HS
- **Tip check:** pending
- **Outstanding `human` phases:** Phase 5

## Followups
