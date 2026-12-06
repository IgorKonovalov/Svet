//! The far field's skeleton (ADR-0028, ADR-0095) on the software adapter, under both draws: a
//! box 150 m away on a ground plane is absent with the far field off and hit at exactly its
//! face with it on, the ground splits by distance into the near level and level 1, and a clip
//! hit reads no baked store and draws no emissive sample.

mod support;

use support::*;
use svet_render::test_support::{FrameOnce, FrameSetters};
use svet_render::{FarDraw, Frame, GpuWorld, GpuWorldConfig, LightSettings, MirrorWindow, wgpu};
use svet_world::lod::{MipRule, PlaneBoxSource};
use svet_world::{ChunkExtent, MaterialId, VoxelCoord, World};

/// The near store's chunks, and level 1's clip chunks.
const NEAR: ([i32; 3], [i32; 3]) = ([-4, -4, -1], [4, 4, 1]);
const LEVEL1: ([i32; 3], [i32; 3]) = ([-4, -8, -2], [16, 8, 2]);
/// The level windows' radius: level 1's chunks lie within 16 of the eye's.
const CLIP_WINDOW: i32 = 16;
/// `r_full` 4: `s_1 = 2 x 64 = 128` voxels, `w_1 = 64`, the hard switch at 96.
const SWITCH_1: f32 = 96.0;
const EYE: [f32; 3] = [0.5, 0.5, 20.5];
/// The ground's and the box's material.
const GROUND: MaterialId = flythrough::cave::ROCK;

/// The plane with the box at x 1500..1600, y -100..100, z 0..200, the near store generated
/// and level 1 generated over [`LEVEL1`].
fn far_world() -> World {
    let source = PlaneBoxSource::new(GROUND).with_box([1500, -100, 0], [1600, 100, 200], GROUND);
    let world = World::generate(ChunkExtent::new(NEAR.0, NEAR.1), &source, &cave_table());
    world.generate_clip(
        1,
        ChunkExtent::new(LEVEL1.0, LEVEL1.1),
        MipRule::Half,
        &source,
        4,
    );
    world
}

struct FarRig {
    device: wgpu::Device,
    queue: wgpu::Queue,
    gpu: GpuWorld,
    frame: Frame,
}

/// `world` mirrored with level 1 placed (when `levels` is 1) and drawn by `draw`.
fn far_rig(world: &World, draw: FarDraw, levels: u8) -> Option<FarRig> {
    let place = Place {
        focus: VoxelCoord(EYE.map(|v| v as i32)),
        levels,
        clip_window: CLIP_WINDOW,
        clip_records: 2048,
        budget: 192 << 20,
    };
    rig_at(world, draw, &place, [SWITCH_1, f32::MAX, f32::MAX, 1.0e9])
}

/// Where and how large the far field is placed.
struct Place {
    focus: VoxelCoord,
    levels: u8,
    clip_window: i32,
    clip_records: u32,
    budget: u64,
}

/// `world` mirrored with levels 1 to `place.levels` placed around `place.focus`, drawn by
/// `draw` with the switch distances `switch`.
fn rig_at(world: &World, draw: FarDraw, place: &Place, switch: [f32; 4]) -> Option<FarRig> {
    let budget = place.budget;
    let (device, queue) = software_device(budget)?;
    let cfg = GpuWorldConfig {
        budget_bytes: budget,
        clip_window: place.clip_window,
        clip_records: place.clip_records,
        ..GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()))
    };
    let mut gpu = GpuWorld::with_config(&device, &queue, cfg);
    while svet_render::test_support::sync_now(&mut gpu, world)
        .expect("the mirror fits")
        .pending_chunks
        > 0
    {}
    let mut enc = device.create_command_encoder(&Default::default());
    let up = gpu
        .upload_far(world, place.focus, place.levels, (true, true), 4, &mut enc)
        .expect("the clip records fit");
    queue.submit([enc.finish()]);
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    println!("far upload: {up:?}");
    let mut frame = Frame::new(&device, &queue, WIDTH, HEIGHT);
    frame.set_resolution(svet_render::settings::LightingResolution::Full);
    frame.set_far_field(draw, switch);
    Some(FarRig {
        device,
        queue,
        gpu,
        frame,
    })
}

/// One pixel of the hit buffer: its position and `t`, its normal, material and level, and
/// whether it hit.
struct Px {
    p: [f32; 4],
    n: [f32; 3],
    level: u16,
    found: bool,
}

impl FarRig {
    /// The hit buffer of one frame of the eye looking +x.
    fn hits(&self) -> Vec<Px> {
        self.hits_from(&camera_looking_x(EYE))
    }

    /// The hit buffer of one frame from `camera`.
    fn hits_from(&self, camera: &svet_render::Camera) -> Vec<Px> {
        self.frame
            .render(&self.gpu, camera, &LightSettings::at_eye());
        let pos = svet_render::debug::read_rgba32f(
            &self.device,
            &self.queue,
            svet_render::debug::hit_positions(&self.frame),
        );
        let info = svet_render::debug::read_rgba16u(
            &self.device,
            &self.queue,
            svet_render::debug::hit_records(&self.frame),
        );
        pos.iter()
            .zip(&info)
            .map(|(p, r)| Px {
                p: *p,
                n: svet_render::test_support::octa16_normal(r[0], r[1]),
                level: (r[3] >> 7) & 3,
                found: r[3] & 1 != 0,
            })
            .collect()
    }
}

/// The pixel whose ray passes nearest `(1500, 0.5, 20.5)`: the image's centre, the eye's height.
const BOX_PX: (u32, u32) = (WIDTH / 2, HEIGHT / 2);

fn px_index((x, y): (u32, u32)) -> usize {
    (y * WIDTH + x) as usize
}

fn near(a: [f32; 3], b: [f32; 3]) -> bool {
    (0..3).all(|k| (a[k] - b[k]).abs() < 1e-3)
}

/// The ground below the horizon and the box, under `draw`: every ground hit on z = 0 with
/// normal +z, the near level inside the switch, level 1 only past it (under the march, every
/// ground hit past it); the box's face at x = 1500, normal -x, level 1.
fn the_skeleton_under(draw: FarDraw) {
    let world = far_world();
    let Some(rig) = far_rig(&world, draw, 1) else {
        return;
    };
    let hits = rig.hits();
    let mut ground = [0usize; 2];
    for (i, h) in hits.iter().enumerate() {
        if !h.found || h.p[0] >= 1500.0 - 1e-3 {
            continue;
        }
        let t = h.p[3];
        assert!(
            h.p[2].abs() < 1e-3,
            "pixel {i}: a ground hit at z {}",
            h.p[2]
        );
        assert!(near(h.n, [0.0, 0.0, 1.0]), "pixel {i}: normal {:?}", h.n);
        if t < SWITCH_1 {
            assert_eq!(h.level, 0, "pixel {i} at t {t}");
        }
        if h.level == 1 {
            assert!(t >= SWITCH_1, "pixel {i}: level 1 at t {t}");
        }
        if draw == FarDraw::March && t >= SWITCH_1 {
            assert_eq!(h.level, 1, "pixel {i} at t {t}");
        }
        ground[usize::from(h.level)] += 1;
    }
    println!("{draw:?}: ground hits by level {ground:?}");
    assert!(ground[0] > 1000 && ground[1] > 1000, "{ground:?}");
    let b = &hits[px_index(BOX_PX)];
    assert!(b.found, "the box pixel hits");
    assert!(
        (b.p[0] - 1500.0).abs() < 1e-3,
        "the box face at x {}",
        b.p[0]
    );
    assert!(near(b.n, [-1.0, 0.0, 0.0]), "the box normal {:?}", b.n);
    assert_eq!(b.level, 1);
}

/// Plan 0033 Phase 1 bar 1 under the march (arm A).
#[test]
fn a_box_at_150_m_is_hit_with_the_far_field_on_by_the_march() {
    the_skeleton_under(FarDraw::March);
}

/// Plan 0033 Phase 1 bar 1 under the raster pass (arm B).
#[test]
fn a_box_at_150_m_is_hit_with_the_far_field_on_by_the_mesh() {
    the_skeleton_under(FarDraw::Raster);
}

/// With no clip levels the box pixel misses, and no ground hit lies past the near extent.
#[test]
fn with_no_clip_levels_the_box_is_absent() {
    let world = far_world();
    let Some(rig) = far_rig(&world, FarDraw::March, 0) else {
        return;
    };
    let hits = rig.hits();
    assert!(!hits[px_index(BOX_PX)].found, "the box pixel misses");
    let beyond = hits
        .iter()
        .filter(|h| h.found && h.p[0] >= (NEAR.1[0] * 64) as f32)
        .count();
    assert_eq!(beyond, 0, "ground hits past the near extent");
}

/// Plan 0033 Phase 1 bar 2: with the near store baked and counted, no face misses it, and
/// every level-1 pixel's emissive sample is exactly 0, under both draws.
#[test]
fn a_clip_hit_reads_no_store_and_is_not_missing() {
    let world = far_world();
    for draw in [FarDraw::March, FarDraw::Raster] {
        let Some(mut rig) = far_rig(&world, draw, 1) else {
            return;
        };
        bake_around(
            &mut rig.gpu,
            &mut rig.frame,
            &world,
            EYE.map(|v| v as i32),
            4,
            64,
        );
        rig.frame.light_mut().set_count_store(true);
        let hits = rig.hits();
        let stats = rig.frame.light().read_store_stats();
        let light = svet_render::debug::read_float(
            &rig.device,
            &rig.queue,
            svet_render::debug::irradiance(&rig.frame),
        );
        let mut far = 0;
        for (i, h) in hits.iter().enumerate() {
            if h.found && h.level == 1 {
                far += 1;
                assert_eq!(
                    [light[i][0], light[i][1], light[i][2]],
                    [0.0; 3],
                    "{draw:?}: pixel {i}'s emissive sample"
                );
            }
        }
        println!("{draw:?}: missing {}, level-1 pixels {far}", stats.missing);
        assert_eq!(stats.missing, 0, "{draw:?}: store_missing");
        assert!(far > 1000, "{draw:?}: {far} level-1 pixels");
    }
}

/// Plan 0033 Phase 11 bar 1: with the camera still and no upscaler (so no jitter), two
/// consecutive frames' hit buffers are bit-equal, the position and `t`, the normal (the clip
/// normal's gradient), the material and the flags with the level, under both draws.
#[test]
fn a_still_camera_gets_the_same_far_hits_every_frame() {
    let world = far_world();
    for draw in [FarDraw::March, FarDraw::Raster] {
        let Some(rig) = far_rig(&world, draw, 1) else {
            return;
        };
        let read = || {
            rig.frame
                .render(&rig.gpu, &camera_looking_x(EYE), &LightSettings::at_eye());
            let pos = svet_render::debug::read_rgba32f(
                &rig.device,
                &rig.queue,
                svet_render::debug::hit_positions(&rig.frame),
            );
            let info = svet_render::debug::read_rgba16u(
                &rig.device,
                &rig.queue,
                svet_render::debug::hit_records(&rig.frame),
            );
            (pos, info)
        };
        let (a, b) = (read(), read());
        let far = a.1.iter().filter(|r| (r[3] >> 7) & 3 == 1).count();
        assert!(far > 1000, "{draw:?}: {far} level-1 pixels");
        let pos_differ =
            a.0.iter()
                .zip(&b.0)
                .filter(|(x, y)| x.map(f32::to_bits) != y.map(f32::to_bits))
                .count();
        let info_differ = a.1.iter().zip(&b.1).filter(|(x, y)| x != y).count();
        assert_eq!(
            (pos_differ, info_differ),
            (0, 0),
            "{draw:?}: pixels differing between frames"
        );
    }
}

/// Plan 0033 brief 11d: `LookSettings::far_filter` leaves a hit above the far normal's band
/// alone. Under the band `[4, 8]`, from 5 voxels over the ground looking down (every hit within
/// 9 voxels, so a voxel spans more than 14 pixels), the plane arm's hit records and its normals
/// view are bit-equal to the filter off's. From the skeleton's pose (level 1 past 96 voxels,
/// where a voxel spans under a pixel) the arm moves some record, so it ran.
#[test]
fn a_hit_above_the_far_normals_band_keeps_its_record_under_each_filter() {
    use svet_render::settings::{FarFilter, LookSettings, ViewMode};
    let world = far_world();
    let Some(mut rig) = far_rig(&world, FarDraw::March, 1) else {
        return;
    };
    let down = svet_render::Camera {
        pitch: -1.5,
        ..camera_looking_x([EYE[0], EYE[1], 5.5])
    };
    let mut shot = |filter: FarFilter, camera: &svet_render::Camera| {
        rig.frame.set_look(LookSettings {
            view: ViewMode::Normals,
            far_normal: LookSettings::DEFAULT_FAR_NORMAL,
            far_filter: filter,
            ..LookSettings::default()
        });
        rig.frame.render(&rig.gpu, camera, &LightSettings::at_eye());
        let info = svet_render::debug::read_rgba16u(
            &rig.device,
            &rig.queue,
            svet_render::debug::hit_records(&rig.frame),
        );
        (info, rig.frame.read_rgba8())
    };
    let off = shot(FarFilter::Off, &down);
    assert!(off.0.iter().all(|r| r[3] & 1 != 0), "every pixel hits");
    for filter in FarFilter::ALL {
        let (info, img) = shot(filter, &down);
        assert!(info == off.0, "{filter:?}: the records differ");
        assert!(img == off.1, "{filter:?}: the normals view differs");
    }
    let far = camera_looking_x(EYE);
    let off = shot(FarFilter::Off, &far).0;
    let plane = shot(FarFilter::Plane, &far).0;
    let moved = off.iter().zip(&plane).filter(|(a, b)| a != b).count();
    println!("the plane arm moved {moved} records from the skeleton's pose");
    assert!(moved > 0, "the plane arm moved no record");
}

/// Plan 0033 Phase 12 bar 2: the ruins' `canyon` shot (seed 1) with a small near store (the
/// eye's chunk and one on each side, the switch to level 1 at 64 voxels) and levels 1 and 2
/// placed around the eye over the canyon's heights. More than 1000 pixels miss with the far
/// field off and are hits of level 1 or 2 under each draw, and of the pixels both draws hit at
/// a level, the draws' `t` agree within one cell of the coarser level (`2^level` voxels) on at
/// least 99 %.
#[test]
fn the_canyon_has_a_far_field_under_both_arms() {
    let source = ruins::RuinsSource::standalone(1);
    let shot = source.shot("canyon").expect("seed 1 has the canyon shot");
    let c = shot.eye.map(|v| v.div_euclid(64));
    let near = ChunkExtent::new(c.map(|v| v - 1), c.map(|v| v + 2));
    let world = World::generate(near, &source, &ruins::materials());
    let (lo, hi) = source.canyon.z_range();
    let radius = 8;
    for k in 1..=2u8 {
        let span = 64 << k;
        let cc = shot.eye.map(|v| v.div_euclid(span));
        let extent = ChunkExtent::new(
            [cc[0] - radius, cc[1] - radius, lo.div_euclid(span)],
            [
                cc[0] + radius + 1,
                cc[1] + radius + 1,
                (hi + ruins::MAX_HEIGHT).div_euclid(span) + 1,
            ],
        );
        world.generate_clip(k, extent, MipRule::Half, &source, 4);
    }
    let place = Place {
        focus: VoxelCoord(shot.eye),
        levels: 2,
        clip_window: 14,
        clip_records: 8192,
        budget: 512 << 20,
    };
    // Level 1 from 64 voxels (`s_1 - w_1 / 2` at a near radius of 1.5 chunks), level 2 from
    // 768, the far limit 1800: inside each level's 8 clip chunks around the eye.
    let switch = [64.0, 768.0, f32::MAX, 1800.0];
    let camera = flythrough::camera_looking_at(
        shot.eye.map(|v| v as f32 + 0.5),
        shot.target.map(|v| v as f32 + 0.5),
    );
    let hits = |draw| rig_at(&world, draw, &place, switch).map(|rig| rig.hits_from(&camera));
    let Some(off) = hits(FarDraw::Off) else {
        return;
    };
    let (Some(march), Some(raster)) = (hits(FarDraw::March), hits(FarDraw::Raster)) else {
        return;
    };
    for (draw, far) in [("march", &march), ("raster", &raster)] {
        let filled = off
            .iter()
            .zip(far)
            .filter(|(o, f)| !o.found && f.found && f.level >= 1)
            .count();
        println!("{draw}: {filled} pixels missing with the far field off hit a level");
        assert!(filled > 1000, "{draw}: {filled} pixels");
    }
    let (mut both, mut agree) = (0usize, 0usize);
    for (m, r) in march.iter().zip(&raster) {
        if !(m.found && r.found && m.level >= 1 && r.level >= 1) {
            continue;
        }
        both += 1;
        let cell = f32::from(1u16 << m.level.max(r.level));
        if (m.p[3] - r.p[3]).abs() <= cell {
            agree += 1;
        }
    }
    println!("the draws agree on {agree} of {both} far pixels");
    assert!(both > 1000 && agree * 100 >= both * 99, "{agree} of {both}");
}
