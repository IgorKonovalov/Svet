//! Five-level far clipmap, MeshPool eviction and L0..L5 dissolve stitch tests (Plan 0201,
//! ADR-0142).

use super::*;
use svet_world::lod::ClipCoord;

/// Plan 0201 Phase 1: a 5-level `PlaneBoxSource` world renders finite (`0` `NaN`/`Inf`) hits
/// across all 5 `FLAG_FAR_LEVELS` tint bands out to `far_limit`, while `Profile::Portable`
/// continues drawing 2 levels.
#[test]
fn five_levels_tint_bands_and_portable_two_levels() {
    assert_eq!(
        svet_runtime::far::far_levels(svet_render::Profile::Portable),
        2,
        "Portable keeps 2 clip levels"
    );
    assert_eq!(
        svet_runtime::far::far_levels(svet_render::Profile::Floor),
        5,
        "Floor uses 5 clip levels"
    );

    let source = PlaneBoxSource::new(GROUND);
    let world = World::generate(
        ChunkExtent::new([-2, -3, -1], [4, 3, 1]),
        &source,
        &cave_table(),
    );
    for level in 1..=svet_world::lod::CLIP_LEVELS {
        world.generate_clip(
            level,
            ChunkExtent::new([-1, -3, -1], [4, 3, 1]),
            MipRule::Half,
            &source,
            4,
        );
    }

    let eye = [0.5, 0.5, 160.5];
    let cam = svet_render::Camera {
        pitch: -0.35,
        ..camera_looking_x(eye)
    };
    let switch = [240.0, 460.0, 920.0, 1850.0, 3700.0, 7200.0];
    let Some((device, queue)) = software_device(128 << 20) else {
        return;
    };
    let cfg = GpuWorldConfig {
        budget_bytes: 128 << 20,
        clip_window: 4,
        clip_records: 256,
        clip_quads: 1 << 18,
        ..GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()))
    };
    let mut gpu = GpuWorld::with_config(&device, &queue, cfg);
    gpu.set_focus(VoxelCoord(eye.map(|v| v as i32)));
    gpu.set_far(5, switch);
    while svet_render::test_support::sync_now(&mut gpu, &world)
        .expect("5-level mirror fits")
        .pending_chunks
        > 0
        || svet_render::debug::far_stats(&gpu).is_some_and(|s| s.pending > 0)
    {}
    let mut frame = Frame::new(&device, &queue, 160, 90);
    frame.set_far_field(true, switch);
    svet_render::debug::set_far_seam(&mut frame, 0.0, 0.0);
    frame.set_sky(Some(svet_render::sky::Sky::uniform(1.0)));
    svet_render::debug::set_far_levels_view(&mut frame, true);
    frame.reset_history();
    frame.render(&gpu, &cam, &LightSettings::at_eye());

    let pos = svet_render::debug::read_rgba32f(
        &device,
        &queue,
        svet_render::debug::hit_positions(&frame),
    );
    let info =
        svet_render::debug::read_rgba16u(&device, &queue, svet_render::debug::hit_records(&frame));
    let rgba = svet_render::debug::read_rgba8(&device, &queue, frame.target());

    let mut by_level = [0usize; 6];
    let mut rgb_sum = [[0u64; 3]; 6];
    for (i, (p, r)) in pos.iter().zip(&info).enumerate() {
        assert!(
            p.iter().all(|v| v.is_finite()),
            "pixel {i}: non-finite hit_pos {p:?}"
        );
        if r[3] & 1 == 0 {
            continue;
        }
        let level = usize::from((r[3] >> 7) & 7);
        assert!(level <= 5, "pixel {i}: invalid level {level}");
        assert!(
            p[3] <= switch[5] + 64.0,
            "pixel {i}: hit t={} past far_limit={}",
            p[3],
            switch[5]
        );
        by_level[level] += 1;
        let px = &rgba[i * 4..i * 4 + 3];
        for c in 0..3 {
            rgb_sum[level][c] += u64::from(px[c]);
        }
    }
    println!("5-level hits by level: {by_level:?}");
    for level in 0..=5 {
        assert!(
            by_level[level] >= 25,
            "expected >= 25 hits at L{level}, got {by_level:?}"
        );
    }
    // Check FLAG_FAR_LEVELS tint signatures: L1 red, L2 green, L3 blue, L4 yellow, L5 magenta.
    let mean = |l: usize| -> [f64; 3] {
        let n = by_level[l] as f64;
        [
            rgb_sum[l][0] as f64 / n,
            rgb_sum[l][1] as f64 / n,
            rgb_sum[l][2] as f64 / n,
        ]
    };
    let [r1, g1, b1] = mean(1);
    let [r2, g2, b2] = mean(2);
    let [r3, g3, b3] = mean(3);
    let [r4, g4, b4] = mean(4);
    let [r5, g5, b5] = mean(5);
    println!(
        "FLAG_FAR_LEVELS mean RGB: L1=({r1:.1},{g1:.1},{b1:.1}) L2=({r2:.1},{g2:.1},{b2:.1}) L3=({r3:.1},{g3:.1},{b3:.1}) L4=({r4:.1},{g4:.1},{b4:.1}) L5=({r5:.1},{g5:.1},{b5:.1})"
    );
    assert!(r1 > g1 + 5.0 && r1 > b1 + 5.0, "L1 red tint");
    assert!(g2 > r2 + 5.0 && g2 > b2 + 5.0, "L2 green tint");
    assert!(b3 > r3 + 5.0 && b3 > g3 + 5.0, "L3 blue tint");
    assert!(r4 > b4 + 5.0 && g4 > b4 + 5.0, "L4 yellow tint");
    assert!(r5 > g5 + 5.0 && b5 > g5 + 5.0, "L5 magenta tint");

    // Profile::Portable draws 2 levels only (reusing the same device/frame).
    let p_levels = svet_runtime::far::far_levels(svet_render::Profile::Portable);
    let p_switch = [240.0, 460.0, f32::MAX, f32::MAX, f32::MAX, 920.0];
    gpu.set_far(p_levels, p_switch);
    while svet_render::test_support::sync_now(&mut gpu, &world)
        .expect("portable mirror fits")
        .pending_chunks
        > 0
        || svet_render::debug::far_stats(&gpu).is_some_and(|s| s.pending > 0)
    {}
    frame.set_far_field(true, p_switch);
    frame.reset_history();
    frame.render(&gpu, &cam, &LightSettings::at_eye());
    let p_pos = svet_render::debug::read_rgba32f(
        &device,
        &queue,
        svet_render::debug::hit_positions(&frame),
    );
    let p_info =
        svet_render::debug::read_rgba16u(&device, &queue, svet_render::debug::hit_records(&frame));
    let mut p_by_level = [0usize; 6];
    for (i, (p, r)) in p_pos.iter().zip(&p_info).enumerate() {
        assert!(
            p.iter().all(|v| v.is_finite()),
            "portable pixel {i}: non-finite {p:?}"
        );
        if r[3] & 1 != 0 {
            p_by_level[usize::from((r[3] >> 7) & 7)] += 1;
        }
    }
    println!("Portable 2-level hits by level: {p_by_level:?}");
    assert!(p_by_level[0] >= 25 && p_by_level[1] >= 25 && p_by_level[2] >= 25);
    assert_eq!(&p_by_level[3..], &[0, 0, 0], "Portable draws only 2 levels");
}

/// Plan 0201 Phase 2: `MeshPool` holds `0` live draws for `L5` chunks whose nearest point
/// exceeds `far_limit`, releases a level-`k` chunk's quads once every covering level-`(k-1)`
/// (or level-`0` near) chunk is mirrored, restores the parent draw with `0` sky holes if a
/// finer chunk evicts, and keeps reserved 5-level far VRAM `<= 680 MB` (`<= 0.72 GB`).
#[test]
fn mesh_pool_evicts_past_far_limit_and_covered_chunks_with_zero_sky_holes() {
    let source = PlaneBoxSource::new(GROUND);
    // Near world covers `[0..2, 0..2, -2..2)` (`2x2x2` children of L1 `(0, 0, -1)` and `(0, 0, 0)`).
    let world = World::generate(
        ChunkExtent::new([0, 0, -2], [2, 2, 2]),
        &source,
        &cave_table(),
    );
    // Generate L5 chunks strictly past `far_limit = 12_000`: x = 6 starts at 12,288 > 12,000 + 64,
    // plus air `L5 (0, 0, 0)` at the camera origin so `far_haze_walk` sees the coarsest level
    // present around the eye without adding any L5 quads.
    world.generate_clip(
        5,
        ChunkExtent::new([6, 0, -1], [8, 1, 1]),
        MipRule::Half,
        &source,
        4,
    );
    world.generate_clip(
        5,
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        MipRule::Half,
        &source,
        4,
    );
    // Generate L2 `(0, 0, -1)` (covered footprint `[0..256, 0..256, -256..0]`) plus air above it
    // so its top face is exposed (`uniform_drawn == true`).
    world.generate_clip(
        2,
        ChunkExtent::new([0, 0, -1], [1, 1, 1]),
        MipRule::Half,
        &source,
        4,
    );

    let switch = [640.0, 1400.0, 2800.0, 5600.0, 11200.0, 12000.0];
    let Some((device, queue)) = software_device(128 << 20) else {
        return;
    };
    let cfg = GpuWorldConfig {
        budget_bytes: 128 << 20,
        clip_window: 8,
        clip_records: 256,
        clip_quads: 1 << 18,
        ..GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()))
    };
    let mut gpu = GpuWorld::with_config(&device, &queue, cfg);
    gpu.set_focus(VoxelCoord([32, 32, 32]));
    gpu.set_far(5, switch);
    let drain = |g: &mut GpuWorld, w: &World| {
        while svet_render::test_support::sync_now(g, w)
            .expect("mirror fits")
            .pending_chunks
            > 0
            || svet_render::debug::far_stats(g).is_some_and(|s| s.pending > 0)
        {}
    };
    drain(&mut gpu, &world);

    // 1. L5 chunks strictly past far_limit are held in chunk_table but take 0 MeshPool quads;
    //    L2 `(0, 0, -1)` holds live quads while its L1 children are absent.
    let s1 = svet_render::debug::far_stats(&gpu).expect("far stats");
    assert!(s1.solid[4] >= 2, "past-limit L5 solid chunks held: {s1:?}");
    assert_eq!(
        s1.quads[4], 0,
        "L5 chunks strictly past far_limit must hold 0 live draws: {s1:?}"
    );
    assert!(
        s1.quads[1] > 0,
        "uncovered L2 chunk must hold live draws: {s1:?}"
    );

    // 2. Load all 8 covering L1 children (`[0..2, 0..2, -2..0]`, plus air `[0..2, 0..2, 0..1]`):
    //    L2 `(0, 0, -1)` becomes fully covered -> releases its MeshPool quads (`quads[1] == 0`);
    //    L1 `(0, 0, -1)` is covered by 8 mirrored L0 near chunks -> releases its own quads while
    //    the 3 outer L1 solid chunks (`(1,0,-1)`, `(0,1,-1)`, `(1,1,-1)`) keep theirs (18 quads).
    world.generate_clip(
        1,
        ChunkExtent::new([0, 0, -2], [2, 2, 1]),
        MipRule::Half,
        &source,
        4,
    );
    let mut loaded = Vec::new();
    for z in -2..1 {
        for y in 0..2 {
            for x in 0..2 {
                loaded.push(ClipCoord::new(1, [x, y, z]));
            }
        }
    }
    gpu.apply_events(&svet_world::stream::StreamEvents {
        clip_loaded: loaded,
        ..Default::default()
    });
    drain(&mut gpu, &world);
    let s2 = svet_render::debug::far_stats(&gpu).expect("far stats");
    assert_eq!(
        s2.quads[1], 0,
        "fully covered L2 chunk must release its MeshPool quads: {s2:?}"
    );
    // 4 solid L1 chunks at z=-1 have 6 quads each = 24; `(0, 0, -1)` is covered by 8 mirrored
    // L0 near chunks, so only the 3 uncovered L1 solid chunks remain drawn (18 quads).
    assert_eq!(
        s2.quads[0], 18,
        "covered L1 `(0,0,-1)` must release its 6 quads leaving 18 live L1 quads: {s2:?}"
    );

    // 3. Evict/hold back one covering L1 child `(1, 1, -1)` (`[128..256, 128..256, -128..0]`):
    //    L2 `(0, 0, -1)` immediately re-allocates its draw before flush and renders 0 sky holes!
    //    (Note: `hold_clip(..., true)` keeps the held child in `pending`, so sync once.)
    let held_child = ClipCoord::new(1, [1, 1, -1]);
    svet_render::debug::hold_clip(&mut gpu, held_child, true);
    svet_render::test_support::sync_now(&mut gpu, &world).expect("mirror fits");
    let s3 = svet_render::debug::far_stats(&gpu).expect("far stats");
    assert!(
        s3.quads[1] > 0,
        "parent L2 chunk must restore its MeshPool draw when L1 child evicts: {s3:?}"
    );

    let mut frame = Frame::new(&device, &queue, 160, 90);
    frame.set_far_field(true, switch);
    svet_render::debug::set_far_seam(&mut frame, 0.0, 0.0);
    frame.set_sky(Some(svet_render::sky::Sky::uniform(1.0)));
    let mut cam = flythrough::camera_looking_at([184.0, 184.0, 24.0], [196.0, 196.0, 0.0]);
    cam.vfov = 45.0_f32.to_radians();
    frame.reset_history();
    frame.render(&gpu, &cam, &LightSettings::at_eye());
    let pos = svet_render::debug::read_rgba32f(
        &device,
        &queue,
        svet_render::debug::hit_positions(&frame),
    );
    let info =
        svet_render::debug::read_rgba16u(&device, &queue, svet_render::debug::hit_records(&frame));
    let mut holes = 0usize;
    let mut l2_hits = 0usize;
    for (p, r) in pos.iter().zip(&info) {
        if r[3] & 1 == 0 {
            holes += 1;
            continue;
        }
        assert!(p[2].abs() < 1e-2, "ground hit z={} off plane", p[2]);
        if ((r[3] >> 7) & 7) == 2 {
            l2_hits += 1;
        }
    }
    println!("uncovered L1 child fallback: l2_hits={l2_hits}, holes={holes}");
    assert_eq!(holes, 0, "0 sky holes when finer L1 child evicts");
    assert!(
        l2_hits >= 1000,
        "restored L2 parent must cover the evicted L1 child footprint, got {l2_hits}"
    );

    // 4. Release the L1 child -> L2 releases its quads again.
    svet_render::debug::hold_clip(&mut gpu, held_child, false);
    drain(&mut gpu, &world);
    let s4 = svet_render::debug::far_stats(&gpu).expect("far stats");
    assert_eq!(
        s4.quads[1], 0,
        "re-covered L2 chunk must release its MeshPool quads again: {s4:?}"
    );
    assert_five_level_far_vram_under_680mb();
}

/// Asserts that 5-level reserved far VRAM at `Profile::Floor` stays `<= 680 MB` (`<= 0.72 GB`).
fn assert_five_level_far_vram_under_680mb() {
    let floor_cfg = svet_runtime::far::far_mirror_config(
        GpuWorldConfig::default(),
        svet_render::Profile::Floor,
    );
    assert_eq!(floor_cfg.clip_quads, 60_000_000);
    assert_eq!(floor_cfg.clip_window, 23);
    let w = (2 * floor_cfg.clip_window + 1) as u64;
    let side = w * 32;
    let levels = u64::from(svet_world::lod::CLIP_LEVELS);
    let level_col_bytes = (side * side * 4 * 4 / 3) * levels;
    let level_store_bytes = (side * side * levels + (side / 2).pow(2) + (side / 4).pow(2)) * 8;
    let table_bytes = (levels * w.pow(3) + levels * w.pow(2)) * 4;
    let chunks_bytes = levels * w.pow(3) * 16;
    let pool_bytes = u64::from(floor_cfg.clip_quads) * 8;
    let reserved_far =
        level_col_bytes + level_store_bytes + table_bytes + chunks_bytes + pool_bytes;
    println!(
        "5-level reserved far VRAM: {:.1} MB (cap 680.0 MB <= 720.0 MB)",
        reserved_far as f64 / 1_000_000.0
    );
    assert!(
        reserved_far <= 680_000_000,
        "reserved far VRAM {reserved_far} B exceeds 680 MB"
    );
}

/// Smooth sloped terrain `z(x, y) = floor(x / 16) + floor(y / 32)` for 5-level dissolve stitch
/// verification across stepped staircase cells (`Plan 0201 Phase 3`).
#[derive(Clone, Copy)]
struct GentleSlope(MaterialId);

impl GentleSlope {
    fn top(x: i32, y: i32) -> i32 {
        x.div_euclid(16) + y.div_euclid(32)
    }
}

impl svet_world::WorldSource for GentleSlope {
    fn chunk(&self, coord: svet_world::ChunkCoord, out: &mut svet_world::layout::Chunk) {
        let lo = coord.min_voxel().0;
        let (mut z_min, mut z_max) = (i32::MAX, i32::MIN);
        for dy in [0, 63] {
            for dx in [0, 63] {
                let h = Self::top(lo[0] + dx, lo[1] + dy);
                z_min = z_min.min(h);
                z_max = z_max.max(h);
            }
        }
        if lo[2] > z_max {
            *out = svet_world::layout::Chunk::uniform(svet_world::AIR);
            return;
        }
        if lo[2] + 63 <= z_min {
            *out = svet_world::layout::Chunk::uniform(self.0);
            return;
        }
        for slot in 0..svet_world::layout::CHUNK_BRICKS {
            let b = svet_world::layout::brick_of_slot(slot);
            let (bx, by, bz) = (lo[0] + b[0] * 8, lo[1] + b[1] * 8, lo[2] + b[2] * 8);
            let h_min = Self::top(bx, by);
            let h_max = Self::top(bx + 7, by + 7);
            let brick = if bz > h_max {
                svet_world::layout::Brick::Uniform(svet_world::AIR)
            } else if bz + 7 <= h_min {
                svet_world::layout::Brick::Uniform(self.0)
            } else {
                svet_world::layout::Brick::from_fn(|[dx, dy, dz]| {
                    if bz + dz <= Self::top(bx + dx, by + dy) {
                        self.0
                    } else {
                        svet_world::AIR
                    }
                })
            };
            out.set_brick(slot, brick);
        }
    }

    fn coarse_chunk(
        &self,
        at: ClipCoord,
        _rule: MipRule,
        out: &mut svet_world::layout::Chunk,
    ) -> svet_world::lod::ClipFill {
        let e = 1i32 << at.level;
        let half = e / 2 - 1;
        let span = 64 * e;
        let lo = at.min_voxel().map(|v| v as i32);
        let h_min = Self::top(lo[0], lo[1]);
        let h_max = Self::top(lo[0] + span - 1, lo[1] + span - 1);
        if lo[2] > h_max + e {
            return svet_world::lod::ClipFill::Uniform(svet_world::AIR);
        }
        if lo[2] + span <= h_min - e {
            return svet_world::lod::ClipFill::Uniform(self.0);
        }
        let b_span = 8 * e;
        for slot in 0..svet_world::layout::CHUNK_BRICKS {
            let b = svet_world::layout::brick_of_slot(slot);
            let (bx, by, bz) = (
                lo[0] + b[0] * b_span,
                lo[1] + b[1] * b_span,
                lo[2] + b[2] * b_span,
            );
            let bh_min = Self::top(bx, by);
            let bh_max = Self::top(bx + b_span - 1, by + b_span - 1);
            let brick = if bz + half > bh_max {
                svet_world::layout::Brick::Uniform(svet_world::AIR)
            } else if bz + 7 * e + half <= bh_min {
                svet_world::layout::Brick::Uniform(self.0)
            } else {
                svet_world::layout::Brick::from_fn(|[dx, dy, dz]| {
                    let tx = bx + dx * e + half;
                    let ty = by + dy * e + half;
                    let tz = bz + dz * e + half;
                    if tz <= Self::top(tx, ty) {
                        self.0
                    } else {
                        svet_world::AIR
                    }
                })
            };
            out.set_brick(slot, brick);
        }
        svet_world::lod::ClipFill::Cells
    }
}

/// Plan 0201 Phase 3: oblique and nadir views straddling `switch_t[0..4]` with default dissolve
/// seam (`band = 128`, `ramp = 128`) show `0` sky-pinhole pixels across every `L0..L5` ring
/// stitch on lavapipe (`< 9 s`).
#[test]
fn five_level_dissolve_stitch_has_zero_sky_pinholes_oblique_and_nadir() {
    let slope = GentleSlope(GROUND);
    let world = World::generate(
        ChunkExtent::new([-1, -2, -1], [5, 2, 2]),
        &slope,
        &cave_table(),
    );
    for level in 1..=svet_world::lod::CLIP_LEVELS {
        world.generate_clip(
            level,
            ChunkExtent::new([-1, -2, -1], [5, 2, 2]),
            MipRule::Half,
            &slope,
            4,
        );
    }

    let eye = [0.5, 0.5, 160.5];
    let switch = [280.0, 540.0, 1080.0, 2160.0, 4320.0, 8000.0];
    let Some((device, queue)) = software_device(128 << 20) else {
        return;
    };
    let cfg = GpuWorldConfig {
        budget_bytes: 96 << 20,
        clip_window: 5,
        clip_records: 512,
        clip_quads: 1 << 18,
        ..GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()))
    };
    let mut gpu = GpuWorld::with_config(&device, &queue, cfg);
    gpu.set_focus(VoxelCoord(eye.map(|v| v as i32)));
    gpu.set_far(5, switch);
    while svet_render::test_support::sync_now(&mut gpu, &world)
        .expect("mirror fits")
        .pending_chunks
        > 0
        || svet_render::debug::far_stats(&gpu).is_some_and(|s| s.pending > 0)
    {}

    let (w, h) = (96u32, 54u32);
    let mut frame = Frame::new(&device, &queue, w, h);
    frame.set_far_field(true, switch);
    // Default dissolve seam (`band = 128`, `ramp = 128`) active across L0..L5.
    svet_render::debug::set_far_seam(&mut frame, 128.0, 128.0);
    frame.set_sky(Some(svet_render::sky::Sky::uniform(1.0)));

    // 1. Oblique view sweeping across every switch L0..L5 out to far_limit.
    let oblique = svet_render::Camera {
        pitch: -0.35,
        ..camera_looking_x(eye)
    };
    frame.reset_history();
    frame.render(&gpu, &oblique, &LightSettings::at_eye());
    let pos = svet_render::debug::read_rgba32f(
        &device,
        &queue,
        svet_render::debug::hit_positions(&frame),
    );
    let info =
        svet_render::debug::read_rgba16u(&device, &queue, svet_render::debug::hit_records(&frame));
    let (w, h) = (w as usize, h as usize);
    let mut by_level = [0usize; 6];
    let mut pinholes = 0usize;
    for y in 0..h {
        for x in 0..w {
            let i = y * w + x;
            let found = info[i][3] & 1 != 0;
            if found {
                let lvl = usize::from((info[i][3] >> 7) & 7);
                by_level[lvl] += 1;
            } else if y > 0 && y + 1 < h {
                // Any miss strictly bracketed above and below by hits inside `far_limit` is a
                // sky-pinhole pixel in a ring stitch!
                let above_hit = (info[(y - 1) * w + x][3] & 1 != 0)
                    && pos[(y - 1) * w + x][3] < switch[5] - 128.0;
                let below_hit = (info[(y + 1) * w + x][3] & 1 != 0)
                    && pos[(y + 1) * w + x][3] < switch[5] - 128.0;
                if above_hit && below_hit {
                    pinholes += 1;
                }
            }
        }
    }
    println!("oblique L0..L5 dissolve stitch: by_level={by_level:?}, pinholes={pinholes}");
    assert_eq!(pinholes, 0, "oblique view must have 0 sky-pinhole pixels");
    for level in 0..=5 {
        assert!(
            by_level[level] >= 20,
            "oblique view must hit L{level}, got {by_level:?}"
        );
    }

    // 2. Steep nadir-like view looking downward across the L0->L1->L2->L3 dissolve rings.
    let nadir = flythrough::camera_looking_at([0.5, 0.5, 440.5], [180.0, 0.5, 11.0]);
    frame.reset_history();
    frame.render(&gpu, &nadir, &LightSettings::at_eye());
    let n_info =
        svet_render::debug::read_rgba16u(&device, &queue, svet_render::debug::hit_records(&frame));
    let mut nadir_misses = 0usize;
    let mut nadir_levels = [0usize; 6];
    for r in &n_info {
        if r[3] & 1 == 0 {
            nadir_misses += 1;
        } else {
            nadir_levels[usize::from((r[3] >> 7) & 7)] += 1;
        }
    }
    println!("nadir L0..L3 dissolve stitch: levels={nadir_levels:?}, misses={nadir_misses}");
    assert_eq!(
        nadir_misses, 0,
        "nadir view straddling switches must have 0 sky pinholes"
    );
}

const COMPACT_SWITCH: [f32; 6] = [220.0, 440.0, 880.0, 1760.0, 3520.0, 7000.0];

struct StreamedSlopeArm {
    writer: svet_world::WorldWriter,
    residency: svet_world::Residency,
    world: std::sync::Arc<World>,
    streamer: svet_world::Streamer,
    initial_events: svet_world::StreamEvents,
}

impl StreamedSlopeArm {
    fn new(table: &svet_world::MaterialTable, focus: VoxelCoord) -> Self {
        use std::sync::Arc;
        use svet_render::bake::ChunkWork;
        use svet_world::lod::{CLIP_LEVELS, ClipResidency};
        use svet_world::stream::Residency;
        use svet_world::{StreamConfig, Streamer};

        let radii = Residency {
            r_full: 2,
            r_lod: 2,
            hysteresis: 1,
            clip: Some(ClipResidency {
                levels: CLIP_LEVELS,
                r_clip: 3,
                r_clip_inner: Some(3),
                hysteresis: 1,
                rule: MipRule::Half,
            }),
        };
        let (writer, mut residency) = World::new(table).into_writer();
        let world = Arc::clone(writer.world());
        let mut streamer = Streamer::new(
            Arc::new(GentleSlope(GROUND)),
            StreamConfig {
                residency: radii,
                workers: 2,
                persist: Default::default(),
            },
        );
        streamer.set_prep(Some(Arc::new(ChunkWork::new(table))));
        streamer.update(&[focus]);
        let initial_events = streamer.wait_idle(&mut residency);
        Self {
            writer,
            residency,
            world,
            streamer,
            initial_events,
        }
    }

    fn carve_and_stamp(&mut self) -> svet_world::StreamEvents {
        use svet_world::{EditOp, FIXED_ONE, Fixed3, Mode, Prefab, Rot};
        let block = Prefab::uniform([10, 10, 10], GROUND);
        let top_z = GentleSlope::top(24, 24);
        let carve = self
            .writer
            .apply(&EditOp::sphere(
                Fixed3::voxels([24, 24, i64::from(top_z)]),
                10 * FIXED_ONE,
                Mode::Carve,
            ))
            .expect("carve");
        self.streamer.note_edits(&self.world, &carve.touched);
        let stamp = self
            .writer
            .stamp(&block, [42, 42, top_z + 1], Rot::IDENTITY)
            .expect("stamp");
        self.streamer.note_edits(&self.world, &stamp.touched);
        self.streamer.wait_idle(&mut self.residency)
    }
}

fn make_compact_gpu(device: &wgpu::Device, queue: &wgpu::Queue) -> GpuWorld {
    let cfg = GpuWorldConfig {
        budget_bytes: 128 << 20,
        clip_window: 4,
        clip_records: 2048,
        clip_quads: 1 << 19,
        ..GpuWorldConfig::new(MirrorWindow::Follow { side: 7 })
    };
    let mut gpu = GpuWorld::with_config(device, queue, cfg);
    gpu.set_far(svet_world::lod::CLIP_LEVELS, COMPACT_SWITCH);
    gpu
}

fn sync_compact_until_settled(gpu: &mut GpuWorld, world: &World) {
    for _ in 0..128 {
        let st = svet_render::test_support::sync_now(gpu, world).expect("mirror fits");
        let far_pending = svet_render::debug::far_stats(gpu).map_or(0, |s| s.pending);
        if st.pending_chunks == 0 && far_pending == 0 {
            return;
        }
    }
    panic!("GpuWorld failed to settle within 128 syncs");
}

fn assert_no_slope_holes(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &mut Frame,
    gpu: &GpuWorld,
    focus: VoxelCoord,
) {
    let eye = [
        focus.0[0] as f32 + 0.5,
        focus.0[1] as f32 + 0.5,
        focus.0[2] as f32 + 260.5,
    ];
    let look = [
        focus.0[0] as f32 + 160.5,
        focus.0[1] as f32 + 0.5,
        GentleSlope::top(focus.0[0] + 160, focus.0[1]) as f32,
    ];
    let cam = flythrough::camera_looking_at(eye, look);
    frame.reset_history();
    frame.render(gpu, &cam, &LightSettings::at_eye());
    let recs =
        svet_render::debug::read_rgba16u(device, queue, svet_render::debug::hit_records(frame));
    let misses = recs.iter().filter(|r| r[3] & 1 == 0).count();
    assert_eq!(misses, 0, "scroll focus {focus:?} had {misses} sky holes");
}

/// Plan 0216 Phase 3: on a streamed 5-level `GentleSlope` world, (a) once settled and uploaded,
/// live `ClipChunk::Cells` count for unedited coordinates drops to `0` (`>= 85%` reduction in
/// `World::clips` heap bytes); (b) carving and stamping in a near chunk whose covering `L1..L5`
/// clips were already compacted regenerates and patches every affected `ClipMesh` bit-identically
/// (`0` voxel or quad diff vs an uncompacted control); (c) `FarState::scroll` eviction and
/// re-entry re-streams and re-uploads cleanly with `0` sky holes.
#[test]
fn streamed_five_level_compaction_edit_regeneration_and_scroll_reentry() {
    use svet_world::ChunkCoord;
    use svet_world::lod::{CLIP_LEVELS, ClipChunk};

    let Some((device, queue)) = software_device(192 << 20) else {
        return;
    };
    let table = cave_table();
    let focus0 = VoxelCoord([32, 32, 32]);
    let mut comp = StreamedSlopeArm::new(&table, focus0);
    let pre_release_cells = comp.world.clip_cells_count();
    let pre_release_heap = comp.world.clips_heap_bytes();
    assert!(
        pre_release_cells >= 40,
        "settled 5-level GentleSlope must stream >= 40 Cells clips, got {pre_release_cells}"
    );

    let mut gpu_comp = make_compact_gpu(&device, &queue);
    gpu_comp.set_focus(focus0);
    gpu_comp.apply_events(&comp.initial_events);
    sync_compact_until_settled(&mut gpu_comp, &comp.world);

    // (a) Settled uploaded ring compacts all unedited `ClipChunk::Cells` to 0 (>= 85% heap drop).
    assert_eq!(comp.world.clip_cells_count(), 0);
    assert!(
        comp.world.clips_heap_bytes() * 100 <= pre_release_heap * 15,
        "World::clips heap bytes must drop by >= 85%: before={pre_release_heap}"
    );
    let far_st = svet_render::debug::far_stats(&gpu_comp).unwrap();
    assert_eq!(far_st.refused, [0, 0, 0]);
    assert!(far_st.cells.iter().sum::<u32>() > 0);

    // (b) Runtime carve + stamp on compacted world vs uncompacted control.
    let mut ctrl = StreamedSlopeArm::new(&table, focus0);
    assert_eq!(ctrl.world.clip_cells_count(), pre_release_cells);
    let ev_comp_edit = comp.carve_and_stamp();
    let ev_ctrl_edit = ctrl.carve_and_stamp();

    let target_chunk = ChunkCoord([0, 0, GentleSlope::top(24, 24).div_euclid(64)]);
    for level in 1..=CLIP_LEVELS {
        let at = ClipCoord::of_chunk(level, target_chunk);
        let got_clip = comp.world.clip(at).expect("compacted patched clip");
        let want_clip = ctrl.world.clip(at).expect("control patched clip");
        assert!(matches!(got_clip.as_ref(), ClipChunk::Cells(_)));
        assert_eq!(got_clip, want_clip, "L{level} {at:?} voxel/brick mismatch");
        assert_eq!(
            svet_render::debug::far_clip_quad_words(&comp.world, at),
            svet_render::debug::far_clip_quad_words(&ctrl.world, at),
            "L{level} {at:?} ClipMesh quad mismatch"
        );
    }

    gpu_comp.apply_events(&ev_comp_edit);
    sync_compact_until_settled(&mut gpu_comp, &comp.world);

    let mut gpu_ctrl = make_compact_gpu(&device, &queue);
    gpu_ctrl.set_focus(focus0);
    gpu_ctrl.apply_events(&ctrl.initial_events);
    gpu_ctrl.apply_events(&ev_ctrl_edit);
    sync_compact_until_settled(&mut gpu_ctrl, &ctrl.world);

    let mut frame = Frame::new(&device, &queue, 96, 54);
    frame.set_far_field(true, COMPACT_SWITCH);
    svet_render::debug::set_far_seam(&mut frame, 128.0, 128.0);
    frame.set_sky(Some(svet_render::sky::Sky::uniform(1.0)));

    let nadir_edit = flythrough::camera_looking_at([24.5, 24.5, 360.5], [32.5, 32.5, 16.0]);
    frame.reset_history();
    frame.render(&gpu_comp, &nadir_edit, &LightSettings::at_eye());
    let rec_comp =
        svet_render::debug::read_rgba16u(&device, &queue, svet_render::debug::hit_records(&frame));
    let pos_comp = svet_render::debug::read_rgba32f(
        &device,
        &queue,
        svet_render::debug::hit_positions(&frame),
    );
    frame.reset_history();
    frame.render(&gpu_ctrl, &nadir_edit, &LightSettings::at_eye());
    let rec_ctrl =
        svet_render::debug::read_rgba16u(&device, &queue, svet_render::debug::hit_records(&frame));
    let pos_ctrl = svet_render::debug::read_rgba32f(
        &device,
        &queue,
        svet_render::debug::hit_positions(&frame),
    );
    assert_eq!(rec_comp, rec_ctrl);
    assert_eq!(pos_comp, pos_ctrl);

    // (c) `FarState::scroll` eviction and re-entry with 0 sky holes and exact geometry match.
    let focus_far = VoxelCoord([2_336, 32, GentleSlope::top(2_336, 32) + 16]);
    comp.streamer.update(&[focus_far]);
    let ev_far = comp.streamer.wait_idle(&mut comp.residency);
    assert!(!ev_far.clip_evicted.is_empty());
    gpu_comp.set_focus(focus_far);
    gpu_comp.apply_events(&ev_far);
    sync_compact_until_settled(&mut gpu_comp, &comp.world);
    assert_no_slope_holes(&device, &queue, &mut frame, &gpu_comp, focus_far);

    comp.streamer.update(&[focus0]);
    let ev_back = comp.streamer.wait_idle(&mut comp.residency);
    assert!(!ev_back.clip_loaded.is_empty());
    gpu_comp.set_focus(focus0);
    gpu_comp.apply_events(&ev_back);
    sync_compact_until_settled(&mut gpu_comp, &comp.world);
    assert_eq!(
        svet_render::debug::far_stats(&gpu_comp).unwrap().refused,
        [0, 0, 0]
    );
    assert_no_slope_holes(&device, &queue, &mut frame, &gpu_comp, focus0);

    frame.reset_history();
    frame.render(&gpu_comp, &nadir_edit, &LightSettings::at_eye());
    let rec_reentry =
        svet_render::debug::read_rgba16u(&device, &queue, svet_render::debug::hit_records(&frame));
    let pos_reentry = svet_render::debug::read_rgba32f(
        &device,
        &queue,
        svet_render::debug::hit_positions(&frame),
    );
    for (i, (got, want)) in rec_reentry.iter().zip(&rec_ctrl).enumerate() {
        assert_eq!((got[2], got[3]), (want[2], want[3]), "pixel {i}");
    }
    assert_eq!(pos_reentry, pos_ctrl);
}
