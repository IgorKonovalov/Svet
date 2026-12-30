# ADR-0151: Diegetic spatial audio uses a callback hydrophone filter, consumer-supplied thunder PCM banks and client-side foley

> **Status:** proposed
> **Date:** 2026-12-30
> **Related plan(s):** [Plan 0215](../plans/0215-diegetic-spatial-audio-foley-and-cc0-thunder.md)

## Context

`svet-audio` (`ADR-0006`, `ADR-0015`, `ADR-0021`, `ADR-0134`) mixes 32 turning HRTF voices plus `WeatherSynth` in `0.468 ms` per 256-frame `48 kHz` callback block (`docs/nfr.md` §9) with zero callback heap allocations and only two dependencies (`cpal` and `svet-world`), keeping `crates/svet-audio` lean and publishable on `crates.io` (`ADR-0145`). Despite that acoustic core, `apps/flythrough` still plays only manual `H`/`J`/`T` test knocks and procedural weather beds, leaving four audible gaps in live worlds.

First, crossing below a `LIQUID` surface changes visuals (`ADR-0029`, `ADR-0146`) and rigid-body buoyancy (`ADR-0135`) while airborne audio continues unattenuated. Second, procedural filtered noise (`WeatherSynth::ThunderBank` in `ADR-0134`) works well for continuous rain, wind and cave drips, whereas one-shot supersonic shockwaves such as close thunder cracks and rolling canyon peals lack the transient snap and chest resonance of real field recordings — yet bundling multi-megabyte WAVs or codec crates inside `crates/svet-audio` would bloat the published library crate. Third, outdoor surf, breeze and day/night bioacoustics disappear or leak uniformly indoors unless positioned as world emitters traced through `Acoustics` (`World::trace_materials`). Fourth, `CharacterController` footsteps, `BodyWorld::drain_contact_events` collisions (`ADR-0127`, `ADR-0137`) and `EditResult` carves emit rich deterministic material metadata that has no diegetic foley path, and audio playback must never feed back into deterministic `svet-world` or `OpLog` hashes.

## Decision

> We keep `crates/svet-audio` zero-codec and asset-free on `crates.io`: `Mixer` gains a zero-allocation per-sample smoothed submerged hydrophone filter (`Command::SetSubmerged(f32)`) and an optional consumer-supplied `Arc<[Sound]>` thunder PCM sample bank (`Command::SetThunderSamples`, retired off-callback through `Recycler`) that spatializes distance-banded mono recordings through the existing `dist / 343 m/s` propagation delay, fractional pitch variation, air-absorption low-pass, shelter muffling and dual-FDN reverb while falling back to `ADR-0134` procedural thunder when unset; apps and games decode their own CC0 compressed clips (`<= 300 KiB` in `apps/flythrough`) at startup and drive portal-occluded outdoor/surf/bioacoustic emitters, material footsteps and priority-capped `ContactEvent` / `EditResult` foley strictly on the client outside `svet-world` and `OpLog`.

## Consequences

### Positive
- `crates/svet-audio` adds zero Cargo dependencies, zero bundled audio recordings, and zero callback allocations or deallocations (`Recycler` drops replaced `Arc<[Sound]>` banks on the control thread), keeping total `32` turning HRTF voices + `WeatherSynth` + hydrophone filter within `docs/nfr.md` §9's `<= 1.0 ms` callback budget.
- Consumers can supply custom CC0 or studio-recorded `Sound` thunder banks (or leave the bank empty for automatic `ADR-0134` procedural synthesis in headless/minimal builds).
- Placing virtual outdoor, shoreline-surf, cascade, fire-plume (`ThermalEmitter`) and day/night bioacoustic voices in world space around the listener lets `Acoustics` naturally muffle and directionally focus outdoor ambience through open doorways, windows and cave mouths, while `StormSample` rain and wind squalls duck birdsong and crickets automatically.
- Footsteps and `ContactEvent` / `EditResult` foley read existing material rows and post-step physics sinks strictly on the client, leaving server ticks, `OpLog` wire bytes and world hashes bit-identical whether audio is enabled or muted.

### Negative
- `apps/flythrough` carries a small (~150-line) zero-dependency pure-Rust IMA-ADPCM decoder and `<= 300 KiB` of CC0 mono thunder clips plus explicit `SOURCES.md` and `dist/README-TESTER.txt` provenance records.
- `ThunderBank` holds `Arc<[Sound]>` clip references across up to four concurrent strike slots (`~1.0–1.5 MiB` decoded mono `f32` PCM in RAM when `--audio` is active) and requires monotonic fractional-index resampling in the callback loop.
- Virtual portal/ambience emitters consume `4–8` of `Mixer`'s `64` voice slots, requiring a strict client voice budget and impulse-priority cap so dense rubble bursts never starve primary gameplay or ambience voices.

## Alternatives considered

### Alternative A: Bundle thunder recordings and an audio decoder crate inside `crates/svet-audio`
Embedding compressed audio assets via `include_bytes!` and pulling `symphonia`, `hound` or `lewton` into `crates/svet-audio` would make sample-based thunder automatic without consumer wiring. Rejected because `crates/svet-audio` is a published `crates.io` engine crate (`ADR-0145`, `10 MiB` compressed upload limit and strict `cargo deny` dependency policy): forcing every downstream game to download and license our testbed's thunder recordings and a general-purpose codec stack violates library minimalism when `Sound` already accepts decoded mono `48 kHz` `f32` PCM.

### Alternative B: Global indoor/underwater volume ducking instead of ray-probed portal voices and a callback hydrophone stage
Scaling master ambience gain by a single listener `sky_vis` or `submerged` scalar avoids virtual outdoor voices and stereo biquad state on `Mixer`. Rejected because global gain ducking collapses spatial cues: stepping inside a cathedral doorway or cave mouth would silence the ocean or storm symmetrically instead of localizing sound through the open portal, and underwater immersion needs high-frequency low-pass rolloff (~520 Hz) plus shifted direct-to-FDN balance rather than quiet full-bandwidth air audio.

### Alternative C: Emit foley triggers as logged `OpLog` operations or inside `svet-physics`
Generating audio events inside `svet-physics::BodyWorld::step` or serializing foley commands in `svet-net`'s `OpLog` would centralize event dispatch. Rejected because `svet-physics` and `svet-world` are headless, deterministic crates (`ADR-0001`, `ADR-0127`), and `BodyWorld::drain_contact_events` plus `EditResult` already expose deterministic post-step material and impulse summaries that each client can map to local procedural synthesis with zero wire growth.

## Outcome

_(Appended only at acceptance if implementation falsified something above; dated; never rewrite.)_
