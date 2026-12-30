# NFR section 9: audio, the readings

> The budgets are in `../nfr.md` section 9, one bullet per figure; this file holds every
> reading taken against them, each naming its machine, bench and commit. New readings go here.
> A reading that replaces a proposal also updates the bullet in `nfr.md`. A bare `§N` in this
> text is a section of `nfr.md`. Moved here from `nfr.md` on 2026-12-01.

The baseline CPU is not on hand, so every reading is dev reference: Ryzen 9 5900HS laptop,
release, the quiet-box protocol of Plan 0006's close (exclusive machine lock, 1-minute load
average under 2, no other process above 7 % CPU), 44a1582's tree unless stated. Readings taken
under a load average of 9 to 21 are in Plan 0006's Close triggers as superseded figures.

## The paired protocol for a relative mixer bound (ADR-0020)

**Paired mixer readings (ADR-0020, 2026-10-21).** A plan's *relative* bound on `cargo bench -p
svet-audio --bench mixer` (within N percent of the parent's) is read with both builds compiled
with `RUSTFLAGS="-C llvm-args=-align-loops=64"` and `CARGO_TARGET_DIR=target/aligned`. Each build
gets three alternating runs in one exclusive perf-lock hold, with the 1-minute load and the top
processes stated, and each case's median of the three criterion medians is compared. The
default-flag pair may be logged beside it, but it does not decide the bound: the placement of
the FIR loop alone moved the static case by 5.8 percent in Plan 0020 Phase 13. The *absolute*
mixer figures below are read on the default build, the code that ships, under the quiet-box
protocol above. Other benches keep default-flag paired readings unless their plan adopts this.

## The readings, by budget line

- **Mixer callback, 32 HRTF voices, one 256-frame block:** 1.0 ms on the baseline CPU
  (proposal; 32 x 2 x 128 x 256 = 2.1 million multiply-adds plus filters and taps).
  **Reading (`cargo bench -p svet-audio --bench mixer`, 32 voices of looping noise, each
  low-passed and carrying 16 taps):** 0.3619 ms (0.3615 to 0.3623) static; 0.6667 ms (0.6659
  to 0.6673) with the listener yawing 90 degrees per block, every voice crossfading its HRIR.
  **Silent voices (Plan 0052 Phase 5, 14f3841).** The voice smoothers (own gain, send, gain,
  distance gain) settle on their target within `1e-7` at each block edge and the voice
  low-pass state flushes under reverb's `FLUSH_BELOW`, so a voice at gain 0 no longer decays
  into subnormal floats. **Reading** (`cargo bench -p svet-audio --bench mixer`,
  `mixer_block_silent`, dev box, exclusive perf lock, load 1.36 to 2.96, default build, not the
  ADR-0020 paired protocol): 64 voices at gain 0 after 10 s 1.7909 ms at the base (47 % over 64
  fresh voices' 1.2177 ms), 1.1721 ms at the tip, inside the fresh case's spread (1.1951 to
  1.2164 ms) and under it.
- **HRTF ceiling (arithmetic, Plan 0052; no budget).** The HRIR convolution is the direct form:
  2 ears x 128 taps per sample, 64 x 2 x 128 x 48 000 = 0.79 G multiply-adds a second at 64
  voices (about 1 G with the filters and taps), twice
  that while sources move and every voice crossfades two HRIRs. That is the mixer's ceiling on
  voice count; a partitioned FFT convolution is the step when a consumer needs more voices.
- **`Acoustics::update`, 32 sources:** about 1.0 ms per call, accepted by the owner
  2026-10-17 (D2b) over the plan's 0.5 ms proposal, which had no arithmetic behind it: about
  240 rays of about 100 voxel steps at about 40 ns, each step a chunk-map lookup and lock.
  **Reading (`cargo bench -p flythrough --bench acoustics`, seed-1 level-size cave, listener
  at the spawn, sources 2 to 12 m out, every source due, 512 taps sent):** 1.0294 ms (1.0278
  to 1.0313). Speed-ups (a chunk handle cached across steps, a probe worker thread) are
  followups.
- **Audio RAM:** the pack plus 200 ms delay lines plus scratch (proposal). **Reading:** pack
  3 194 204 B in memory (3 044 420 B on disk); delay line 39 424 B per voice, 2 523 136 B for
  the 64-voice pool allocated at `Mixer::new`.
- **Startup:** pack load under 10 ms (proposal). **Reading:** 13.5 to 13.6 ms in the release
  fly-through over three runs (`--seed 1 --audio --headless --frames 10`, a null-ALSA
  device); 7.1 to 8.9 ms in a release test build. Accepted as the reading (D2c): it runs once.
- **Fly-through readings (`Enter`):** the callback times itself (`OutputStats::busy_max_ms`)
  and the readings line (`Enter`; `F1` before Plan 0080) prints the longest callback over the
  last second, the voices, the active taps and the last acoustics update's time. **Reading
  by the owner, 2026-10-17, `main` at 7e8b3d2, taken under `F1`, with 8 voices playing:**
  callback max 0.429 ms, 128 active taps.
- **Determinism:** `World::trace_materials` is integer and its 500-ray hash is pinned in
  `crates/svet-world/tests/cpu/queries.rs` on both arms; nothing else in `svet-audio` is
  deterministic by contract (§6).
- **Plan 0020 (the late tail, sixteen direction buses, the room fan, gliding taps; closed
  2026-10-21, v0.24.0).** Proposals: mixer block, 32 HRTF voices, static at most 0.6 ms and
  turning at most 1.0 ms; `Acoustics::update`, 32 sources with a 16-ray fan slice, at most
  1.1 ms. **Readings at the close (recorded misses, accepted by the owner 2026-10-21; a
  quiet-box re-read is a followup, then a mixer optimisation if it stays over):** the shipped
  code (Phase 13, c85bac5), default build, dev box, release, exclusive perf lock, median of
  three runs at load average 4.6 to 9.3 with other processes near 100 % CPU: mixer static
  0.6897 ms, turning 1.1441 ms; with the direct delay on, 0.8011 and 1.2577 ms. The same code
  aligned (ADR-0020, load 3.2 to 5.5): 0.657 and 1.110 ms. `Acoustics::update` at Phase 9's
  rays (100 m range, load 13.6 to 9.8): 0.7370 ms. Audio RAM printed by the mixer bench: echo
  lines 116 224 B per voice (7 438 336 B for the 64-voice pool, 600 ms), two tail networks
  3 616 768 B, the pre-delay line 39 424 B, buses 24 512 B, tap slots 8 192 B. **Earlier
  readings, dev box,
  release, exclusive perf lock, svet-audio and both benches as at d7eb1f8, 2026-10-20; the box
  was not quiet (1-minute load average 1.87 to 2.98, and other processes above 7 % CPU: one at
  86 %, two at 37 %), so they read high against the protocol above:** mixer static 0.5078 ms
  (0.5004 to 0.5162), turning 0.8786 ms (0.8700 to 0.8887) (`cargo bench -p svet-audio --bench
  mixer`, 32 voices with 16 taps each into the buses, the 12 m room's tail running);
  `Acoustics::update` 0.8388 ms (0.8327 to 0.8463) (`cargo bench -p flythrough --bench
  acoustics`, the fan's first slice in every call; the fan's rays stop at the first solid
  voxel). Audio RAM printed by the mixer bench: the tail's lines 323 584 B, the buses 24 512 B,
  tap state 128 B per voice (8 192 B for the 64-voice pool); a streamed voice's ring 19 200 B.
  Room estimates the fly-through prints headlessly (`--room N --headless --frames 600`, no
  device): 12 m mfp 7.999 m and T60 2.257 s, 36 m T60 6.770 s, 4 m T60 0.752 s; the seed-1
  streaming spawn mfp 16.082 m, T60 4.537 s, energy -7.5 dB.
- **Plan 0148 Phase 3 (`CROSSFADE_256` LUT and `NaN` guards, 2026-12-18):** `cargo bench -p
  svet-audio --bench mixer` (`"32 HRTF voices"`), default build, Ryzen 9 5900HS, exclusive perf
  lock, **loaded and CPU-capped** (1-minute load 9.33 to 4.52, Tctl 64 to 54 C,
  `CAPPED max 3301/4683 MHz`, not the ADR-0020 paired protocol): static 0.7015 ms (0.7008 to
  0.7022), turning 1.1187 ms (1.1179 to 1.1196); with direct delay, static 0.8122 ms (0.8100 to
  0.8147), turning 1.2276 ms (1.2260 to 1.2292). Turning-minus-static delta dropped from
  0.4544 ms at c85bac5 to 0.4172 ms even while capped at 3.30 GHz; an uncapped quiet-box
  re-read against the 0.6 / 1.0 ms proposals remains owed.
- **Plan 0150 Phase 4 (8-frame dual-ear SIMD `convolve_stereo` and two-slice echo rings,
  2026-12-18, `d20568ba`):** `cargo bench -p svet-audio --bench mixer` (`"32 HRTF voices"`),
  default build, paired pre-Phase-4 binary (`3ceb7225`) vs Phase 4 tip in one exclusive perf-lock
  hold, Ryzen 9 5900HS, **loaded and CPU-capped** (1-minute load 13.03 at lock start,
  `CAPPED max 3301/4683 MHz`, not the ADR-0020 aligned-loops build):
  - Static (32 voices, 16 taps, 16 buses, tail): **0.3760 ms** (`375.99 us`, `[371.52, 382.22]`)
    vs `714.60 us` (`[711.28, 720.00]`, **-47.7% / 1.90x faster**; under 0.6 ms proposal even at
    3.30 GHz cap; tail clearing `0.7098 -> 0.3680 ms`, other `0.7087 -> 0.3679 ms`).
  - Static + direct delay: **0.6228 ms** (`622.82 us`, `[621.81, 624.15]`) vs `828.14 us`
    (`-25.3% / 1.33x faster`).
  - Turning (90 deg/block, every voice crossfading 2 HRIR pairs): **0.6339 ms** (`633.88 us`,
    `[626.08, 642.79]`) vs `1 137.8 us` (`[1 136.1, 1 139.6]`, **-44.5% / 1.79x faster**; under
    1.0 ms proposal even at 3.30 GHz cap; turning-minus-static delta `423.2 -> 257.9 us`, 1.64x
    cut).
  - Turning + direct delay: **0.8863 ms** (`886.26 us`, `[879.08, 895.86]`) vs `1 251.1 us`
    (`-28.0% / 1.41x faster`; under 1.0 ms proposal).
  - An uncapped quiet-box re-read is owed once the 3.30 GHz CPU cap is lifted. Full figures:
    [Plan 0150's readings log](../plans/done/logs/0150.md).
- **Post-`v0.100.0` uncapped 32-voice HRTF mixer reading (`fdafa4f8`, 2026-12-25):** `cargo bench
  -p svet-audio --bench mixer -- --quick "32 HRTF voices"`, default release build, ROG Zephyrus G15
  GA503QS, AMD Ryzen 9 5900HS **uncapped** (exclusive perf lock, 1-minute load `2.37 -> 2.42`, CPU
  `59 -> 76 C`):
  - Listener still (static, 32 voices, LP + 16 taps, 16 buses, tail): **`0.2594 ms`** (`259.38 µs`,
    95 % CI `[258.05, 264.69] µs`, **met** `<= 0.600 ms`, 2.3x under budget; tail clear median
    `0.2627 ms` vs steady `0.2641 ms`).
  - Listener still + direct delay: **`0.4570 ms`** (`456.96 µs`, `[452.11, 458.18] µs`).
  - Listener turning (all 32 voices crossfade): **`0.4293 ms`** (`429.31 µs`, 95 % CI
    `[427.01, 438.53] µs`, **met** `<= 1.000 ms`, 2.3x under budget).
  - Listener turning + direct delay: **`0.6192 ms`** (`619.23 µs`, `[614.74, 620.35] µs`).
  - Audio RAM printed: `pack 3,194,204 B; delay line 116,224 B/voice (7,438,336 B for 64-voice
    pool); buses 24,512 B; tap slots 128 B/voice (8,192 B); tail lines 5,425,152 B (two networks);
    pre-delay line 39,424 B`.
- **Plan 0182 Phase 5 procedural `WeatherSynth` (`ADR-0134`, 2026-12-28):** `cargo bench -p
  svet-audio --bench mixer -- "weather:|32 HRTF voices.*turning"`, release build, ROG Zephyrus G15
  GA503QS, AMD Ryzen 9 5900HS **uncapped** (exclusive perf lock, 1-minute load `7.82 -> 3.83`, CPU
  `89 -> 84 C`, `3861 -> 3387 MHz`; `live/p5-audio-bench.log`,
  [`docs/plans/logs/0182.md`](../plans/done/logs/0182.md)):
  - `weather: one 256-frame block, idle`: **`0.00075 ms`** (`747.15 ns`, 95 % CI
    `[746.09, 748.29] ns`; exact `0.0` output).
  - `weather: one 256-frame block, full storm + drips + 2 overlapping thunders` (layered stereo
    pink/velvet rain wash + `24`-slot Poisson stone/foliage/puddle drop pool + gapless wind bed +
    seed-/distance-varied thunder archetypes up to `7.2 s`): **`0.0157 ms`** (`15.725 µs`, 95 % CI
    `[15.681, 15.770] µs`, **met** `<= 0.050 ms`, 3.2x under budget).
  - `mixer: one 256-frame block, 32 HRTF voices turning + full storm + 2 thunders`: **`0.4677 ms`**
    (`467.65 µs`, 95 % CI `[465.52, 470.80] µs`, **met** `<= 1.000 ms`, 2.1x under budget; baseline
    32 voices turning `492.17 µs` / with direct delay `637.04 µs`).
  - `WeatherSynth` fixed RAM printed: **`1,254,448 B` (`1.196 MiB`)** (`3.0 s` stereo valley-echo
    ring + `4` thunder slots supporting `7.5 s` body envelopes, `0 B` WAV assets, `0` callback
    allocations).
