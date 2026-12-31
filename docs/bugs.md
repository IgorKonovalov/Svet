<!-- next-bug: 0021 -->
# Active bugs

Ephemeral ledger of active (`open` or `taken:plan:MMMM`) defects ([ADR-0153](adrs/0153-ephemeral-single-file-bug-ledger-and-on-demand-cli.md)). Query and edit with `node scripts/bugs.mjs`; entries are deleted on fix (`git log -S BUG-NNNN -p docs/bugs.md` is the archive).

### BUG-0001 [major · flythrough · open] `--source nepal` omits `khumbu-turf` grass and `SMOOTH_NORMAL` foliage rows
- **Cite:** `apps/flythrough/src/run/tables.rs:73`, `apps/flythrough/src/run/tables.rs:93` · **Found:** 2026-12-30 (`3f3b1a694`)
- **Repro:** `cargo run --release -p flythrough -- --source nepal --shot tarn --profile rich --headless --settled-start --settle-far --frames 2 --still-at 1 --still-dir live` (`~/Work/svet-live-archive/owner-stills/bugs/BUG-0001.png`)
- **Symptom:** `grass_materials_for` omits `khumbu-turf` (`0` grass slots, bare `10 cm` stepped meadow terraces) and `styles_for` omits `nepal`, `ruins` and `beach` foliage rows (`SMOOTH_NORMAL` missing on `Rich`).

### BUG-0002 [minor · flythrough · taken:plan:0227] `--castle` registers clean Gothic `STONE` and `LIMESTONE` as swamp vine hosts
- **Cite:** `apps/flythrough/src/run/tables.rs:134` · **Found:** 2026-12-30 (`3f3b1a694`)
- **Repro:** `cargo run --release -p flythrough -- --source outdoor --castle-shot loggia --profile rich --headless --settled-start --frames 2 --still-at 1 --still-dir live` (`~/Work/svet-live-archive/owner-stills/bugs/BUG-0002.png`)
- **Symptom:** `foliage_materials_for` pushes `castle::STONE` and `castle::LIMESTONE` into `vine_hosts`, sprouting dangling green swamp vines from clean Gothic belfry lancets, buttresses and vaulted loggia lintels.

### BUG-0003 [minor · svet-render · open] `--source nepal` `FarSkirt` shows vertical shadow bands on steep snow massifs
- **Cite:** `crates/svet-render/src/shaders/far_skirt.wgsl:254` · **Found:** 2026-12-30 (`3f3b1a694`)
- **Repro:** `cargo run --release -p flythrough -- --source nepal --shot tarn --time 13:15 --profile rich --headless --settled-start --settle-far --frames 2 --still-at 1 --still-dir live` (`~/Work/svet-live-archive/owner-stills/bugs/BUG-0003.png`)
- **Symptom:** Steep `4-20 km` snow walls on the right massif display quantized dark vertical/grid shadow bars from the `32-64 m` toroidal skirt post grid across morning, midday and afternoon sun angles.

### BUG-0004 [minor · svet-render · taken:plan:0217] `CloudQuality::High` cirrus domain-warp pinches into spiral vortices
- **Cite:** `crates/svet-render/src/shaders/clouds_common.wgsl:554` · **Found:** 2026-12-30 (`3f3b1a694`)
- **Repro:** `cargo run --release -p flythrough -- --source beach --shot lagoon --profile rich --headless --settled-start --settle-far --frames 2 --still-at 1 --still-dir live` (`~/Work/svet-live-archive/owner-stills/bugs/BUG-0004.png`)
- **Symptom:** Isotropic high-curl domain warp twists `9-11 km` cirrus into localized circular stirred-paint swirls rather than elongated wind-sheared ice streaks.

### BUG-0005 [major · flythrough · open] Synchronous single-threaded PNG deflate stalls 4K `--still-at` and `--take` at ~3.1 s/frame
- **Cite:** `apps/flythrough/src/run/still.rs:240` · **Found:** 2026-12-30 (`3f3b1a694`)
- **Repro:** `cargo run --release -p flythrough -- --source outdoor --profile rich --render 3840x2160 --headless --pre-roll near --frames 3 --still-at 1 --still-dir live`
- **Symptom:** `write_png` encodes on the frame thread with default single-threaded zlib compression, blocking the loop for `~3.10 s/frame` at `3840x2160` (`56x` slower than the `~55 ms` GPU render on RTX 3080 Laptop).

### BUG-0006 [major · flythrough · open] `--inspect` TCP socket stays undrained until `--settled-start` finishes
- **Cite:** `apps/flythrough/src/run/mod.rs:153`, `apps/flythrough/src/run/frame.rs:217` · **Found:** 2026-12-30 (`3f3b1a694`)
- **Repro:** `cargo run --release -p flythrough -- --source ruins --headless --settled-start --frames 2 --inspect 127.0.0.1:8586`
- **Symptom:** `inspector: listening` prints at boot before `--settled-start`'s `20-150 s` pre-roll/settle loop, during which `inspect_step` is never polled, timing out clients with standard `5-10 s` `hello` read timeouts.

### BUG-0007 [minor · svet-sim · open] `SurfaceMover` holds `spider.rig` outer leg tips 10-20 cm above convex terrain crests
- **Cite:** `crates/svet-sim/src/surface.rs:366` · **Found:** 2026-12-30 (`3f3b1a694`)
- **Repro:** `cargo run --release -p flythrough -- --source outdoor --spawn edge --trees sparse --woods biomes --entities 1 --entities-walk on --model apps/flythrough/assets/entities/spider/spider.rig --profile rich --headless --settled-start --frames 61 --still-at 60 --still-dir live` (`~/Work/svet-live-archive/owner-stills/bugs/BUG-0007.png`)
- **Symptom:** Smoothed `SurfaceMover` support-plane clearance prevents inner-step clipping on `10 cm`-stepped hillcrests, leaving outer `spider.rig` leg tips visibly hovering above convex ridges at low grazing angles.

### BUG-0008 [major · flythrough · open] `sync_carve_ghost` cannot hide, casts stone shadow and shifts off-center above 2.0 m
- **Cite:** `apps/flythrough/src/run/placement.rs:508` · **Found:** 2026-12-30 (`3f3b1a694`)
- **Repro:** `cargo run --release -p flythrough -- --castle --headless --settled-start --frames 2 --still-at 1 --still-dir live`
- **Symptom:** Runs with no hide toggle under `H` / `--headless`, spawns a shadow-casting `mat = 1` grey stone sphere, and clamps `corner` offset at `20` voxels (`2.0 m`) while `DIG_RANGE` reaches `30` (`3.0 m`).

### BUG-0009 [major · svet-render · open] `--internal-scale 1` bypasses both FSR 2 NativeAA jitter and all bloom passes
- **Cite:** `crates/svet-render/src/frame/encode.rs:295`, `crates/svet-render/src/frame/bloom.rs:376` · **Found:** 2026-12-30 (`3f3b1a694`)
- **Repro:** `cargo run --release -p flythrough -- --source outdoor --profile rich --render 1920x1080 --internal-scale 1 --headless --pre-roll near --frames 6 --still-at 5 --still-dir live`
- **Symptom:** `self.up.fsr` is omitted at `1.0x` scale instead of running FSR 2 NativeAA, disabling subpixel jitter TAA and short-circuiting 5-level `ADR-0096` bloom (`bloom.rs:376` gates on `self.up.fsr.is_some()`).

### BUG-0010 [minor · flythrough · open] Inspector `set_number` rejects intermediate floats when the label prefix is included
- **Cite:** `apps/flythrough/src/inspect/verbs.rs:484` · **Found:** 2026-12-30 (`3f3b1a694`)
- **Repro:** `cargo test -p flythrough inspect::`
- **Symptom:** `set_number` parses `want.trim().parse::<f64>()` instead of `first_number(want)`, so `set\tcloud cover\t0.12` snaps to `0.10` while canonical `set\tcloud cover\tcloud cover 0.12` fails with `err 3 out of range`.

### BUG-0011 [major · svet-render · open] `svf_tuft_density` `d <= 0.605` cutoff leaves multi-meter bare grass clearings and omits `MOSS`
- **Cite:** `crates/svet-render/src/shaders/subvoxel_fill.wgsl:295` · **Found:** 2026-12-30 (`3f3b1a694`)
- **Repro:** `cargo run --release -p flythrough -- --source outdoor --woods sizes --profile rich --headless --settled-start --frames 2 --still-at 1 --still-dir live` (`~/Work/svet-live-archive/owner-stills/bugs/BUG-0011.png`)
- **Symptom:** `0.58 * m + 0.42 * c <= 0.605` zeroes blades across `~65-75%` of `GRASS` terrain on a `3.2 m` macro grid (leaving bare `10 cm` stair-steps), and `--woods biomes` `MOSS` rows are absent from `grass_materials_for`.

### BUG-0012 [major · svet-render · open] Sky turns black while `sky_aerial` sun glow stays lit after `1 off profile` toggle
- **Cite:** `crates/svet-render/src/sky.rs:357` · **Found:** 2026-12-19
- **Repro:** `cargo run --release -p flythrough -- --source ruins --time 17:15 --aerial 50` (`~/Work/svet-live-archive/owner-stills/bugs/BUG-0012.jpg`)
- **Symptom:** Toggling a profile-tracked `RenderSettings` row (`1 off profile` in HUD) under `sky_on() + SKY_AERIAL` turns the sky background `#000000` while forward-scatter sun glow and direct terrain light stay bright.

### BUG-0013 [major · svet-render · open] Rare transient full-white or full-black sky flash during `32x` turbo flight
- **Cite:** `crates/svet-render/src/sky.rs:357` · **Found:** 2026-12-26
- **Repro:** `cargo run --release -p flythrough -- --source beach --shot shore --profile rich`
- **Symptom:** During `Shift+Ctrl` `32x` (`96 m/s`) turbo flight, the sky region occasionally flashes pure white or pure black for a single frame while terrain shading stays intact (`SkyLuts` / `NaN` / `AutoExposure`).

### BUG-0014 [minor · svet-render · open] Thin exterior walls show a bright interior floor seam from `8`-voxel `bake::Store` interpolation
- **Cite:** `crates/svet-render/src/shaders/store_read.wgsl:517` · **Found:** 2026-12-21
- **Repro:** `cargo run --release -p flythrough -- --source outdoor --castle-shot nave --headless --settled-start --frames 2 --still-at 1 --still-dir live` (`~/Work/svet-live-archive/owner-stills/bugs/BUG-0014.jpg`)
- **Symptom:** Where an `8`-voxel `bake::Store` brick straddles a thin outer church wall, 2x2 bilinear `store_tap` interpolation blends exterior sky visibility onto the interior floor margin along the wall base.

### BUG-0015 [minor · svet-render · open] `Brick::Uniform` emissive bricks emit `0` `LightSample`s in `scan_masks`
- **Cite:** `crates/svet-render/src/gpu_world/emitters.rs:92` · **Found:** 2026-11-13
- **Repro:** `cargo test -p svet-render gpu_world::emitters`
- **Symptom:** `scan_masks` extracts emitter candidate samples from `Brick::Full` masks only, so a solid `8x8x8` `Brick::Uniform` made of an emissive material emits zero light samples on exposed faces.

### BUG-0016 [minor · svet-render · open] Narrow `--far-normal 0,0.01` band places all visible chunks in near tier and stalls bake queue
- **Cite:** `crates/svet-render/src/bake/queue/tiers.rs:86` · **Found:** 2026-12-06
- **Repro:** `cargo run --release -p flythrough -- --source outdoor --far-normal 0,0.01 --headless --frames 360`
- **Symptom:** `--far-normal 0,0.01` routes every in-view chunk into `tiers.rs`'s near band and stalls post-pre-roll bake job opening for `320` frames.

### BUG-0017 [minor · svet-render · open] Detached `svet-entity` / `svet-physics` bodies lose `SMOOTH_NORMAL` gradient normals and rest TAA
- **Cite:** `crates/svet-render/src/shaders/entity.wgsl:196`, `crates/svet-render/src/shaders/temporal.wgsl:465` · **Found:** 2026-12-30
- **Repro:** `cargo run --release -p flythrough -- --source outdoor --woods biomes --spawn grove --profile rich` (`~/Work/svet-live-archive/owner-stills/bugs/BUG-0017.jpg`)
- **Symptom:** `entity_part` returns flat axis-aligned cube face normals instead of `3x3x3` occupancy gradients on `SMOOTH_NORMAL` rows, and `temporal.wgsl` disables still-camera jitter AA on resting bodies (`!rec.entity`).

### BUG-0018 [minor · svet-render · open] Windows draws `2-3x` darker than Linux on laptop display with identical `Bgra8Unorm` bytes
- **Cite:** `crates/svet-render/src/present.rs:7` · **Found:** 2026-11-15
- **Repro:** `cargo run --release -p flythrough -- --level --still-at 60 --still-dir live`
- **Symptom:** Both OSes configure `Bgra8Unorm` with matching sRGB encode, yet the Windows laptop panel displays `2-3x` darker than Linux (Windows HDR-on-SDR brightness scaling or iGPU Vari-Bright).

### BUG-0019 [minor · notre-dame · taken:plan:0224] 2.5D FarField macro_surface extrudes 69 m West Towers as solid unlouvered beige blocks beyond 95 m
- **Cite:** `apps/notre-dame/src/lib.rs:285` · **Found:** 2026-12-30 (`d97dfcba1`)
- **Repro:** `cargo run --release -p flythrough -- --headless --source notre-dame --shot skyline --settled-start --frames 8 --still-at 4 --still-dir live` (`/home/igor/Work/svet-live-archive/owner-stills/bugs/bug-0019-nd-farfield-west-towers.png`)
- **Symptom:** Beyond the 94.4 m (1,888-voxel) 5 cm FarField switch, 2.5D macro_surface samples the z=1380 West Tower roof slab and extrudes solid ashlar vertical skirts down all four faces, wiping out the dark twin slate bell-chamber louvers on distant east/skyline views.

### BUG-0020 [minor · notre-dame · open] Night Nave lead roof shows orange step flecks near L0/L1 clip boundary
- **Cite:** `apps/notre-dame/src/roof.rs:195` · **Found:** 2026-12-31 (`10b21921e`)
- **Repro:** `cargo run --release -p flythrough -- --source notre-dame --profile rich --shot parvis --time 21:30 --lamp off` (`~/Work/svet-live-archive/owner-stills/bugs/notre-dame-night-roof-amber-flecks.jpg`)
- **Symptom:** From elevated West Parvis at night, horizontal metallic lead-roof batten steps past the West Towers show warm orange flecks across the L0/L1 clip boundary (specular reflection of fleche/buttress floodlights or summary uplight bleed across the vault-attic chunk seam)
