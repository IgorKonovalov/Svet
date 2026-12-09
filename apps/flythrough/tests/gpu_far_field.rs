//! The far field's skeleton (ADR-0028, ADR-0095) on the software adapter, rasterised: a
//! box 150 m away on a ground plane is absent with the far field off and hit at exactly its
//! face with it on, the ground splits by distance into the near level and level 1, and a clip
//! hit reads no baked store and draws no emissive sample. Under the far light history a far face
//! at rest keeps the picture of its first frames, and a far record past level 1's start keeps no
//! light from a pass that brought it inside as a store face; over the ramp past it the store's
//! light is the accumulated part, and no sun leaks into cast shadow where the seam passes. A far
//! rest under the upscaler's jitter is still along a cast shadow's edge.

mod support;

use support::*;
use svet_render::test_support::{FrameOnce, FrameSetters};
use svet_render::{Frame, GpuWorld, GpuWorldConfig, LightSettings, MirrorWindow, wgpu};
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

/// `world` mirrored with level 1 placed (when `levels` is 1), the far field drawn when `on`.
fn far_rig(world: &World, on: bool, levels: u8) -> Option<FarRig> {
    let place = Place {
        focus: VoxelCoord(EYE.map(|v| v as i32)),
        levels,
        clip_window: CLIP_WINDOW,
        clip_records: 2048,
        budget: 192 << 20,
    };
    rig_at(world, on, &place, [SWITCH_1, f32::MAX, f32::MAX, 1.0e9])
}

/// Where and how large the far field is placed.
struct Place {
    focus: VoxelCoord,
    levels: u8,
    clip_window: i32,
    clip_records: u32,
    budget: u64,
}

/// `world` mirrored with levels 1 to `place.levels` placed around `place.focus`, drawn when
/// `on` with the switch distances `switch`.
fn rig_at(world: &World, on: bool, place: &Place, switch: [f32; 4]) -> Option<FarRig> {
    let (device, queue) = software_device(place.budget)?;
    Some(rig_with(device, queue, world, on, place, switch))
}

/// [`rig_at`] on `device` and `queue`.
fn rig_with(
    device: wgpu::Device,
    queue: wgpu::Queue,
    world: &World,
    on: bool,
    place: &Place,
    switch: [f32; 4],
) -> FarRig {
    let budget = place.budget;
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
    let meshing =
        svet_render::FarMeshing::around(&gpu, world, place.focus, place.levels).whole(world, 4);
    let up = gpu
        .upload_far(world, place.focus, place.levels, Some(meshing), &mut enc)
        .expect("the clip records fit");
    queue.submit([enc.finish()]);
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    println!("far upload: {up:?}");
    let mut frame = Frame::new(&device, &queue, WIDTH, HEIGHT);
    frame.set_resolution(svet_render::settings::LightingResolution::Full);
    frame.set_far_field(on, switch);
    // The hard switch at level 1's start: the rigs' claims are the levels' by distance; the
    // dissolve's band and ramp are set by the tests that read them.
    svet_render::debug::set_far_seam(&mut frame, 0.0, 0.0);
    FarRig {
        device,
        queue,
        gpu,
        frame,
    }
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

/// Plan 0033 Phase 1 bar 1: the ground below the horizon and the box: every ground hit on
/// z = 0 with normal +z, the near level inside the switch, level 1 only past it; the box's face
/// at x = 1500, normal -x, level 1.
#[test]
fn a_box_at_150_m_is_hit_with_the_far_field_on() {
    let world = far_world();
    let Some(rig) = far_rig(&world, true, 1) else {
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
        ground[usize::from(h.level)] += 1;
    }
    println!("ground hits by level {ground:?}");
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

/// With no clip levels the box pixel misses, and no ground hit lies past the near extent.
#[test]
fn with_no_clip_levels_the_box_is_absent() {
    let world = far_world();
    let Some(rig) = far_rig(&world, true, 0) else {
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
/// every level-1 pixel's emissive sample is exactly 0.
#[test]
fn a_clip_hit_reads_no_store_and_is_not_missing() {
    let world = far_world();
    let Some(mut rig) = far_rig(&world, true, 1) else {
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
                "pixel {i}'s emissive sample"
            );
        }
    }
    println!("missing {}, level-1 pixels {far}", stats.missing);
    assert_eq!(stats.missing, 0, "store_missing");
    assert!(far > 1000, "{far} level-1 pixels");
}

/// Plan 0033 Phase 11 bar 1: with the camera still and no upscaler (so no jitter), two
/// consecutive frames' hit buffers are bit-equal, the position and `t`, the normal (the clip
/// normal's gradient), the material and the flags with the level.
#[test]
fn a_still_camera_gets_the_same_far_hits_every_frame() {
    let world = far_world();
    let Some(rig) = far_rig(&world, true, 1) else {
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
    assert!(far > 1000, "{far} level-1 pixels");
    let pos_differ =
        a.0.iter()
            .zip(&b.0)
            .filter(|(x, y)| x.map(f32::to_bits) != y.map(f32::to_bits))
            .count();
    let info_differ = a.1.iter().zip(&b.1).filter(|(x, y)| x != y).count();
    assert_eq!(
        (pos_differ, info_differ),
        (0, 0),
        "pixels differing between frames"
    );
}

/// Plan 0033 Phase 12 bar 2: the ruins' `canyon` shot (seed 1) with a small near store (the
/// eye's chunk and one on each side, the switch to level 1 at 64 voxels) and levels 1 and 2
/// placed around the eye over the canyon's heights. More than 1000 pixels miss with the far
/// field off and are hits of level 1 or 2 with it on.
#[test]
fn the_canyon_has_a_far_field() {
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
    let hits = |on| rig_at(&world, on, &place, switch).map(|rig| rig.hits_from(&camera));
    let (Some(off), Some(far)) = (hits(false), hits(true)) else {
        return;
    };
    let filled = off
        .iter()
        .zip(&far)
        .filter(|(o, f)| !o.found && f.found && f.level >= 1)
        .count();
    println!("{filled} pixels missing with the far field off hit a level");
    assert!(filled > 1000, "{filled} pixels");
}

/// The 1-in-4 slope's rock, under `4 z < x`, with a box over x 600..650, y -40..40, z 0..250
/// standing out of it, and with `wall` the [`WALL`] up-sun of [`on_patch`]; its coarse path
/// the near chunks' mips (`MipRule::Half` on level 1).
#[derive(Clone, Copy)]
struct Slope {
    wall: bool,
}

/// [`Slope`] without the wall.
const SLOPE: Slope = Slope { wall: false };

/// The wall of [`Slope`]'s `wall`, min and max exclusive: from x 232 to 256,
/// 128 wide across the patch, to z 120. Under a sun 45 degrees up from +x its shadow covers
/// [`on_patch`] (the ray from x 180 on the slope passes x 232 at z 97). It is 24 voxels thick:
/// the column horizon's coarse march (`key_horizon.wgsl`) steps over an 8-voxel wall at some
/// of the patch's pixels.
const WALL: ([i32; 3], [i32; 3]) = ([232, -64, 0], [256, 64, 120]);

impl Slope {
    fn solid(&self, v: [i32; 3]) -> bool {
        let in_box = (600..650).contains(&v[0]) && (-40..40).contains(&v[1]) && v[2] < 250;
        let in_wall = self.wall && (0..3).all(|k| (WALL.0[k]..WALL.1[k]).contains(&v[k]));
        4 * v[2] < v[0] || in_box || in_wall
    }

    /// The one material of the full chunk at `lo` when it has one.
    fn plain(&self, lo: [i32; 3]) -> Option<MaterialId> {
        let hi = lo.map(|v| v + 63);
        let meets_box = lo[0] < 650 && hi[0] >= 600 && lo[1] < 40 && hi[1] >= -40 && lo[2] < 250;
        let meets_wall = self.wall && (0..3).all(|k| lo[k] < WALL.1[k] && hi[k] >= WALL.0[k]);
        if 4 * hi[2] < lo[0] {
            Some(GROUND)
        } else if 4 * lo[2] >= hi[0] && !meets_box && !meets_wall {
            Some(svet_world::AIR)
        } else {
            None
        }
    }
}

impl svet_world::WorldSource for Slope {
    fn chunk(&self, coord: svet_world::ChunkCoord, out: &mut svet_world::layout::Chunk) {
        svet_world::FnSource(|v| {
            if self.solid(v) {
                GROUND
            } else {
                svet_world::AIR
            }
        })
        .chunk(coord, out);
    }

    fn coarse_chunk(
        &self,
        at: svet_world::lod::ClipCoord,
        rule: MipRule,
        out: &mut svet_world::layout::Chunk,
    ) -> svet_world::lod::ClipFill {
        for full in at.full_chunks().coords() {
            match self.plain(full.min_voxel().0) {
                Some(m) => svet_world::lod::write_uniform(out, at, full, m),
                None => {
                    let mut chunk = svet_world::layout::Chunk::default();
                    self.chunk(full, &mut chunk);
                    let mips = svet_world::lod::ChunkMips::build_with(&chunk, rule);
                    svet_world::lod::write_mips(out, at, full, &mips);
                }
            }
        }
        svet_world::lod::ClipFill::Cells
    }
}

/// Level 1's clip chunks over the slope: x to 1024 (the slope's top at the extent's z 256),
/// y within 256 of the eye.
const SLOPE_LEVEL1: ([i32; 3], [i32; 3]) = ([-1, -2, -1], [8, 2, 2]);

/// [`Slope`] with the near store generated and level 1 generated over [`SLOPE_LEVEL1`].
fn slope_world() -> World {
    let world = World::generate(ChunkExtent::new(NEAR.0, NEAR.1), &SLOPE, &cave_table());
    world.generate_clip(
        1,
        ChunkExtent::new(SLOPE_LEVEL1.0, SLOPE_LEVEL1.1),
        MipRule::Half,
        &SLOPE,
        4,
    );
    world
}

/// Plan 0033 brief 11f bar 2: from 20.5 voxels over the foot of a 1-in-4 slope that climbs
/// through level 1's switch (96 voxels at `r_full` 4) and on to x 900, every pixel whose ray
/// meets the slope's plane `z = x / 4` short of x 900 and within 240 voxels of the eye on y is
/// a hit;
/// no level-1 hit lies on a back face of the raster's record (the face's sign against the ray);
/// and each hit lies within one level-1 cell (2 voxels) of the slope's plane or the box's
/// surface.
#[test]
fn the_seam_has_no_hole() {
    let world = slope_world();
    let Some(rig) = far_rig(&world, true, 1) else {
        return;
    };
    let camera = camera_looking_x(EYE);
    let hits = rig.hits_from(&camera);
    let record = svet_render::debug::read_r32i(
        &rig.device,
        &rig.queue,
        svet_render::debug::far_raster_record(&rig.frame).expect("the raster draws"),
    );
    let (fwd, right, up) = camera.basis();
    let tan = (camera.vfov * 0.5).tan();
    let aspect = WIDTH as f32 / HEIGHT as f32;
    let on_box = |p: [f32; 4]| {
        let inside = |m: f32| {
            (600.0 - m..650.0 + m).contains(&p[0])
                && (-40.0 - m..40.0 + m).contains(&p[1])
                && p[2] < 250.0 + m
        };
        inside(2.0) && !inside(-2.0)
    };
    let (mut under, mut far, mut worst) = (0usize, 0usize, 0.0f32);
    for (i, h) in hits.iter().enumerate() {
        let (x, y) = (i as u32 % WIDTH, i as u32 / WIDTH);
        let sx = ((x as f32 + 0.5) / WIDTH as f32 * 2.0 - 1.0) * tan * aspect;
        let sy = (1.0 - (y as f32 + 0.5) / HEIGHT as f32 * 2.0) * tan;
        let d = fwd + right * sx + up * sy;
        // The ray against the plane 4 z = x: t = (x0 - 4 z0) / (4 dz - dx).
        let t = (EYE[0] - 4.0 * EYE[2]) / (4.0 * d.z - d.x);
        let meet = [EYE[0] + d.x * t, EYE[1] + d.y * t];
        if t > 0.0 && meet[0] < 900.0 && meet[1].abs() < 240.0 {
            under += 1;
            assert!(
                h.found,
                "pixel {x},{y}: the slope at x {} is not hit",
                meet[0]
            );
        }
        if !h.found {
            continue;
        }
        let off = (h.p[2] - h.p[0] / 4.0).abs();
        assert!(
            off <= 2.0 || on_box(h.p),
            "pixel {x},{y}: the hit {:?} (level {}) lies {off} voxels off the slope",
            h.p,
            h.level
        );
        if !on_box(h.p) {
            worst = worst.max(off);
        }
        if h.level >= 1 {
            far += 1;
            let r = record[i] as u32;
            let face = (r >> 16) & 7;
            let rel = h.p[(face / 2) as usize] - EYE[(face / 2) as usize];
            let back = if face & 1 == 1 { rel > 0.0 } else { rel < 0.0 };
            assert!(
                !back,
                "pixel {x},{y}: a back face, record {r:#x}, at {:?}",
                h.p
            );
        }
    }
    println!(
        "{under} pixels under the horizon, {far} level-1 hits, the slope's hits within {worst} voxels"
    );
    assert!(
        under > 10_000 && far > 1000,
        "{under} under the horizon, {far} level 1"
    );
}

/// The stepped slope's top: rock under `z = 16 + (x - 64) / 2 + h` past x 64 (one voxel up
/// every two along +x), `h` 0 to 2 voxels by a hash of the column (a rough tread, whose sky
/// and sun visibility differ voxel to voxel), over 512 x 128 voxels.
fn stair_world() -> World {
    let f = |p: [i32; 3]| {
        let h = if p[0] > 64 {
            ((p[0].wrapping_mul(73_856_093) ^ p[1].wrapping_mul(19_349_663)) as u32 >> 7) % 3
        } else {
            0
        };
        if p[2] < 16 + (p[0] - 64).max(0) / 2 + h as i32 {
            GROUND
        } else {
            svet_world::AIR
        }
    };
    World::generate(
        ChunkExtent::new([0, 0, 0], [8, 2, 4]),
        &svet_world::FnSource(f),
        &cave_table(),
    )
}

/// FNV-1a over `bytes`.
fn fnv(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

/// The linear luminance (sRGB decoded, Rec. 709) of each pixel of `rgba`.
fn luminance(rgba: &[u8]) -> Vec<f64> {
    let lin = |c: u8| {
        let c = f64::from(c) / 255.0;
        if c <= 0.04045 {
            c / 12.92
        } else {
            ((c + 0.055) / 1.055).powf(2.4)
        }
    };
    rgba.chunks(4)
        .map(|p| 0.2126 * lin(p[0]) + 0.7152 * lin(p[1]) + 0.0722 * lin(p[2]))
        .collect()
}

/// The mean absolute difference of a `w`-wide image's linear luminance from its 3 x 3 box blur
/// over the pixels `mask` keeps (the edge row and column left out).
fn high_pass(rgba: &[u8], w: usize, mask: &[bool]) -> f64 {
    let lum = luminance(rgba);
    let h = lum.len() / w;
    let (mut sum, mut n) = (0.0, 0usize);
    for y in 1..h - 1 {
        for x in 1..w - 1 {
            let i = y * w + x;
            if !mask[i] {
                continue;
            }
            let mut blur = 0.0;
            for dy in 0..3 {
                for dx in 0..3 {
                    blur += lum[(y + dy - 1) * w + x + dx - 1];
                }
            }
            sum += (lum[i] - blur / 9.0).abs();
            n += 1;
        }
    }
    sum / n.max(1) as f64
}

/// The far rest's reading of [`stair_world`] at `size`: the far pixels' count, the high-pass
/// energy of frames 3 and 40 with the far light history on, and the hash of frame 40 with it
/// off. The slope seen from 40 voxels up looking +x, its treads 48 to 450 voxels away, under a
/// sun 35 degrees up, a still camera and no upscaler, at High's lighting (half resolution, the
/// lamp off, exposure 4 manual) and the far normal's band `[4, 8]`; a far pixel is a hit whose
/// voxel spans at most 4 pixels (the band's weight 1).
fn far_rest_reading(size: [u32; 2]) -> Option<(usize, f64, f64, u64)> {
    use svet_render::settings::LookSettings;
    use svet_render::sky::{Body, SUN_ANGULAR_RADIUS, Sky};
    let world = stair_world();
    let (device, queue) = software_device(64 << 20)?;
    let mut gpu = GpuWorld::with_config(
        &device,
        &queue,
        GpuWorldConfig::new(MirrorWindow::Fixed(world.extent())),
    );
    while svet_render::test_support::sync_now(&mut gpu, &world)
        .expect("the mirror fits")
        .pending_chunks
        > 0
    {}
    let dir = |el: f32, az: f32| {
        let (e, a) = (el.to_radians(), az.to_radians());
        [e.cos() * a.sin(), e.cos() * a.cos(), e.sin()]
    };
    let body = |direction, illuminance| Body {
        direction,
        illuminance,
        angular_radius: SUN_ANGULAR_RADIUS,
    };
    let sky = Sky {
        altitude_zero_z: 16.0,
        ..Sky::new(
            body(dir(35.0, 120.0), [1.0; 3]),
            body(dir(-35.0, 300.0), [0.0; 3]),
        )
    };
    let camera = svet_render::Camera {
        pitch: -0.12,
        ..camera_looking_x([0.5, 64.5, 40.5])
    };
    let high = svet_render::RenderSettings::profile(svet_render::Profile::High);
    let run = |history_far: bool| {
        let mut frame = Frame::new(&device, &queue, size[0], size[1]);
        frame.set_resolution(high.lighting_resolution);
        frame.set_look(LookSettings {
            far_normal: LookSettings::DEFAULT_FAR_NORMAL,
            ..LookSettings::default()
        });
        frame.set_lighting(svet_render::settings::Lighting {
            lamp: false,
            exposure: svet_render::exposure::Exposure::Manual(4.0),
            light_history_far: history_far,
            ..high.lighting
        });
        frame.set_sky(Some(sky));
        let mut shots = Vec::new();
        for i in 1..=40 {
            frame.render_once(&gpu, &camera, &LightSettings::default());
            if i == 3 || i == 40 {
                shots.push(frame.read_rgba8());
            }
        }
        let pos = svet_render::debug::read_rgba32f(
            &device,
            &queue,
            svet_render::debug::hit_positions(&frame),
        );
        (shots, pos)
    };
    let (on, pos) = run(true);
    // A voxel's span in pixels at `t`: the image's width over the view's width there.
    let tan_x = 35f32.to_radians().tan() * size[0] as f32 / size[1] as f32;
    let far: Vec<bool> = pos
        .iter()
        .map(|p| p[3] < 1.0e30 && size[0] as f32 / (2.0 * tan_x * p[3].max(1e-3)) <= 4.0)
        .collect();
    let w = size[0] as usize;
    let (young, rest) = (high_pass(&on[0], w, &far), high_pass(&on[1], w, &far));
    let (off, _) = run(false);
    let reading = (
        far.iter().filter(|&&f| f).count(),
        young,
        rest,
        fnv(&off[1]),
    );
    println!(
        "{size:?}: far pixels {}; history far: high-pass frame 3 {young:.6}, frame 40 {rest:.6}, ratio {:.3}; history off: frame 40 hash {:#018x}",
        reading.0,
        rest / young,
        reading.3
    );
    Some(reading)
}

/// Frame 40 of [`far_rest_reading`] at 160 x 90 and at 320 x 180 with the far light history
/// off, on lavapipe: the images before the far rest's spatial variance (atrous.wgsl
/// `far_rest`), which reads no pixel with the history off. Their far faces take the key light
/// and the shading normal of the prefiltered store's read (ADR-0112, `lit_read`).
const STAIR_OFF_HASH: [u64; 2] = [0xcf19_f52f_093d_1f4d, 0xa5ad_ab9a_e7cc_ba0b];

/// Asserts [`far_rest_reading`] at `size`: more than `min_far` far pixels, frame 40's high-pass
/// energy at most 1.2 times frame 3's, and the history-off frame's hash `off_hash`.
fn assert_far_rest(size: [u32; 2], min_far: usize, off_hash: u64) {
    let Some((far, young, rest, hash)) = far_rest_reading(size) else {
        return;
    };
    assert!(far > min_far, "{far} far pixels");
    assert!(
        rest <= 1.2 * young,
        "the far high-pass at rest {rest:.6} against {young:.6} young"
    );
    assert_eq!(hash, off_hash, "the history-off frame's hash on lavapipe");
}

/// Plan 0033 brief 11e-2 (bar 6), the owner's pick, the gated size (160 x 90): a far face at
/// rest under the far light history keeps the picture of the filter it had while young. Over
/// the far pixels of [`far_rest_reading`], frame 40's high-pass energy is at most 1.2 times
/// frame 3's (every age under the filter's `VARIANCE_AGE`, so its variance is the spatial
/// estimate); with the history off frame 40 hashes to [`STAIR_OFF_HASH`]'s first.
#[test]
fn a_far_face_at_rest_keeps_the_open_filters_picture_small() {
    assert_far_rest([160, 90], 2_500, STAIR_OFF_HASH[0]);
}

/// [`a_far_face_at_rest_keeps_the_open_filters_picture_small`] at 320 x 180.
#[test]
#[ignore = "soak"]
fn a_far_face_at_rest_keeps_the_open_filters_picture() {
    assert_far_rest([WIDTH, HEIGHT], 10_000, STAIR_OFF_HASH[1]);
}

/// The temporal pass's age from which a fallback's running mean is held (`temporal.wgsl`'s
/// `FALLBACK_CAP`).
const FALLBACK_CAP: f32 = 64.0;

/// `slope` over the near chunks x -1..6, y -2..2, z -1..2 (to 384 voxels along x) and level
/// 1's clip chunks over x -1..4, y -1..1, z -1..2 (to 512): [`far_pass`]'s path and the views
/// along it, generated in a third of [`slope_world`]'s time. The near chunks reach well up-sun
/// of [`on_patch`]: the column horizon (`key_horizon.wgsl`) reads open past the near window's
/// edge, and at x 256 a row of the patch's treads 30 voxels from it read lit under a 10-degree
/// sun.
fn pass_world(slope: Slope) -> World {
    let world = World::generate(
        ChunkExtent::new([-1, -2, -1], [6, 2, 2]),
        &slope,
        &cave_table(),
    );
    world.generate_clip(
        1,
        ChunkExtent::new([-1, -1, -1], [4, 1, 2]),
        MipRule::Half,
        &slope,
        4,
    );
    world
}

/// The frames of a no-ray value's fade (`pair.wgsl`'s `FADE_F`).
const FADE_F: usize = 16;

/// One lighting pixel of a frame of [`far_pass`]: its hit's position and `t` (`3e38` on a
/// miss), its shading normal and level (the full pixel's whose hit it took), its accumulated
/// and accumulated direct rgb, its filtered irradiance's luminance and its age.
struct LitPx {
    p: [f32; 4],
    n: [f32; 3],
    level: u16,
    acc: [f32; 3],
    direct: [f32; 3],
    filtered: f64,
    age: f32,
}

/// The linear luminance (Rec. 709) of `c`.
fn lum3(c: [f32; 3]) -> f64 {
    0.2126 * f64::from(c[0]) + 0.7152 * f64::from(c[1]) + 0.0722 * f64::from(c[2])
}

/// The lighting grid of `frame`'s last frame at `size` (full) over `light` (the grid): each
/// lighting pixel's level and normal are those of the full pixel of its block whose hit it took
/// (`composite.wgsl`'s `downsample`), found by its position.
fn lit_pixels(rig: &FarRig, frame: &Frame, size: [u32; 2], light: [u32; 2]) -> Vec<LitPx> {
    use svet_render::debug::{read_float, read_rgba16u, read_rgba32f};
    let (d, q) = (&rig.device, &rig.queue);
    let full = read_rgba32f(d, q, svet_render::debug::hit_positions(frame));
    let info = read_rgba16u(d, q, svet_render::debug::hit_records(frame));
    let pos = read_rgba32f(d, q, svet_render::debug::light_hit_positions(frame));
    let acc = read_float(d, q, svet_render::debug::accumulated(frame));
    let direct = read_float(d, q, svet_render::debug::direct_accumulated(frame));
    let filtered = read_float(d, q, svet_render::debug::filtered(frame));
    let mom = read_float(d, q, svet_render::debug::moments(frame));
    let (sx, sy) = (size[0] / light[0], size[1] / light[1]);
    (0..light[0] * light[1])
        .map(|i| {
            let (lx, ly) = (i % light[0], i / light[0]);
            let p = pos[i as usize];
            let f = (0..sx * sy)
                .map(|k| ((ly * sy + k / sx) * size[0] + lx * sx + k % sx) as usize)
                .find(|&f| full[f] == p)
                .unwrap_or_else(|| {
                    panic!("lighting pixel {lx},{ly}'s hit {p:?} is no full pixel's")
                });
            let (a, dr, fl) = (acc[i as usize], direct[i as usize], filtered[i as usize]);
            LitPx {
                p,
                n: svet_render::test_support::octa16_normal(info[f][0], info[f][1]),
                level: (info[f][3] >> 7) & 3,
                acc: [a[0], a[1], a[2]],
                direct: [dr[0], dr[1], dr[2]],
                filtered: lum3([fl[0], fl[1], fl[2]]),
                age: mom[i as usize][2],
            }
        })
        .collect()
}

/// The marked patch of [`Slope`]: its surface (within a level-1 cell and a voxel) over x
/// 180..230, y -16..16. Under [`Scene::Away`]'s sun it faces away (no key term); under
/// [`Scene::Walled`]'s it looks at the sun from the [`WALL`]'s shadow.
fn on_patch(p: [f32; 4]) -> bool {
    p[3] < 1.0e30
        && (180.0..230.0).contains(&p[0])
        && p[1].abs() <= 16.0
        && (p[2] - p[0] / 4.0).abs() <= 3.0
}

/// Whether a lighting pixel's hit is a far record past `s`: level 1 or more at `t >= s`. A
/// patch pixel that is not reads the store (`hitrec.wgsl`'s `reads_store`).
fn past_s(x: &LitPx) -> bool {
    x.p[3] < 1.0e30 && x.level >= 1 && x.p[3] >= SWITCH_1
}

/// [`far_pass`]'s scene.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Scene {
    /// Brief 11h's: the open slope under a sun 10 degrees up from +x, under the slope's 14
    /// (the patch faces away: no key term); rests of 16, `FALLBACK_CAP` + 8 and 16 frames.
    Away,
    /// The slope with its [`WALL`] under a sun 45 degrees up from +x: the patch looks at the
    /// sun (a key term) from the wall's shadow, for the column horizon and for a far record's
    /// key ray; rests of `FADE_F` + 4 frames.
    Walled,
}

/// What [`far_pass`] read.
struct PassReading {
    /// Over the rest inside `s`: the fewest patch pixels a frame, the patch pixels that read
    /// no store ([`past_s`]) and those whose accumulated rgb is 0.
    inside: (usize, usize, usize),
    /// The first frame of the flight in whose every patch pixel reads the store.
    turn_in: Option<usize>,
    /// The first frame of the flight back whose every patch pixel is [`past_s`]: its index,
    /// its patch pixels and those whose age is over 1.
    back: Option<(usize, usize, usize)>,
    /// Over every frame, the pixels at level 1 or more at `t >= s + ramp` whose accumulated
    /// rgb is not 0; those of them aged `FALLBACK_CAP` or more; the first frame with one.
    kept: (usize, usize, Option<usize>),
    /// Over every frame, the patch's [`past_s`] pixels at `t < s + ramp` (the ramp) and those
    /// of them whose accumulated rgb is 0.
    ramp: (usize, usize),
    /// Over every frame, the patch's store pixels whose direct rgb is not 0, and the last
    /// frame with one.
    store_direct: (usize, Option<usize>),
    /// Over every frame, the patch's pixels whose direct rgb is not 0; the last frame with
    /// one; the largest direct luminance over the patch's mean accumulated luminance in the
    /// rest inside `s`.
    direct: (usize, Option<usize>, f64),
    /// At the last frame of the rest at A before the flight and of the rest inside `s` (under
    /// [`Scene::Walled`] the one before the flight, read alone): the patch pixels, those with
    /// no key term (the shading normal not toward the sun: `key_light_at` 0) and those whose
    /// direct rgb is not 0.
    rests: [(usize, usize, usize); 2],
    /// The patch's mean filtered luminance (`debug::filtered`) in each frame (NaN where the
    /// patch has no pixel).
    filtered: Vec<f64>,
    /// The last frame's patch mean linear luminance over the full pixels.
    lum: f64,
}

impl PassReading {
    /// Counts frame `i`'s `patch` pixels into the ramp's (up to `ramp_end`), the direct part's
    /// and the filtered series; returns the largest direct luminance among them.
    fn tally(&mut self, i: usize, patch: &[&LitPx], ramp_end: f32) -> f64 {
        let mut most = 0.0f64;
        for x in patch {
            if past_s(x) && x.p[3] < ramp_end {
                self.ramp.0 += 1;
                self.ramp.1 += usize::from(x.acc == [0.0; 3]);
            }
            if x.direct != [0.0; 3] {
                self.direct.0 += 1;
                self.direct.1 = Some(i);
                most = most.max(lum3(x.direct));
                if !past_s(x) {
                    self.store_direct.0 += 1;
                    self.store_direct.1 = Some(i);
                }
            }
        }
        let mean = patch.iter().map(|x| x.filtered).sum::<f64>() / patch.len() as f64;
        self.filtered
            .push(if patch.is_empty() { f64::NAN } else { mean });
        most
    }
}

/// A rest's reading of `px` under the sun along `sun`: the patch pixels, those with no key
/// term (the shading normal not toward the sun: `key_light_at` 0) and those whose direct rgb
/// is not 0.
fn rest_reading(px: &[LitPx], sun: [f32; 3]) -> (usize, usize, usize) {
    let dot = |n: [f32; 3]| n[0] * sun[0] + n[1] * sun[1] + n[2] * sun[2];
    let patch = px.iter().filter(|x| on_patch(x.p));
    (
        patch.clone().count(),
        patch.clone().filter(|x| dot(x.n) <= 0.0).count(),
        patch.filter(|x| x.direct != [0.0; 3]).count(),
    )
}

/// [`far_pass`]'s rest A, where the patch lies past `s + 64`.
const PASS_A: [f32; 3] = [0.5, 0.5, 40.5];

/// [`far_pass`]'s eye `k` frames into the flight from [`PASS_A`]: 2 voxels along x and 0.5 up
/// a frame.
fn pass_at(k: u32) -> [f32; 3] {
    [
        PASS_A[0] + 2.0 * k as f32,
        PASS_A[1],
        PASS_A[2] + 0.5 * k as f32,
    ]
}

/// [`far_pass`]'s frame over `rig` (mirroring `world`) at `size` under `scene`: High's lighting
/// (lamp off, exposure 4 manual) and far normal, the sun up from +x (10 degrees under
/// [`Scene::Away`], 45 under [`Scene::Walled`]), the store baked around the patch, level 1 from
/// `s` = 96 with no band and the ramp `ramp`, `hooks` set. Returns it and the sun's direction.
fn pass_frame(
    rig: &mut FarRig,
    world: &World,
    size: [u32; 2],
    ramp: f32,
    hooks: svet_render::settings::LightHooks,
    scene: Scene,
) -> (Frame, [f32; 3]) {
    use svet_render::settings::LookSettings;
    use svet_render::sky::{Body, SUN_ANGULAR_RADIUS, Sky};
    let high = svet_render::RenderSettings::profile(svet_render::Profile::High);
    let mut frame = Frame::new(&rig.device, &rig.queue, size[0], size[1]);
    frame.set_far_field(true, [SWITCH_1, f32::MAX, f32::MAX, 1.0e9]);
    svet_render::debug::set_far_seam(&mut frame, 0.0, ramp);
    frame.set_resolution(high.lighting_resolution);
    frame.set_look(LookSettings {
        far_normal: LookSettings::DEFAULT_FAR_NORMAL,
        ..LookSettings::default()
    });
    frame.set_lighting(svet_render::settings::Lighting {
        lamp: false,
        exposure: svet_render::exposure::Exposure::Manual(4.0),
        ..high.lighting
    });
    let dir = |el: f32, az: f32| {
        let (e, a) = (el.to_radians(), az.to_radians());
        [e.cos() * a.sin(), e.cos() * a.cos(), e.sin()]
    };
    let body = |el: f32, az: f32, illuminance| Body {
        direction: dir(el, az),
        illuminance,
        angular_radius: SUN_ANGULAR_RADIUS,
    };
    let sun_el = match scene {
        Scene::Away => 10.0,
        Scene::Walled => 45.0,
    };
    let sun = dir(sun_el, 90.0);
    frame.set_sky(Some(Sky {
        altitude_zero_z: 0.0,
        ..Sky::new(body(sun_el, 90.0, [1.0; 3]), body(-10.0, 270.0, [0.0; 3]))
    }));
    frame.light_mut().set_light_hooks(hooks);
    bake_around(&mut rig.gpu, &mut frame, world, [205, 0, 51], 1, 64);
    (frame, sun)
}

/// Brief 11h's pass over [`pass_world`] at `size`, under `scene`, on [`pass_frame`]'s frame. The
/// camera rides 40 voxels over the slope looking +x, pitched 0.2 down. With `pass`, it rests at
/// A (0.5, 0.5, 40.5), where the patch lies past `s + 64`; flies 70 frames of 2 voxels along x
/// and 0.5 up to (140.5, 0.5, 75.5), where the patch lies inside `s` at far weight 1; rests;
/// flies back to A in 70 and rests. Without, it rests at A for as many frames. The steps are
/// short so that a pixel's history is mostly taken under the motion (at 7 a frame most of the
/// patch's are dropped where it crosses `s`). Under [`Scene::Walled`] the camera first rests at
/// the inside pose with no history before it, and the history is dropped after it: both rests
/// before the flight are read with no motion before them. Frame indices count that rest.
fn far_pass(
    size: [u32; 2],
    ramp: f32,
    hooks: svet_render::settings::LightHooks,
    pass: bool,
    scene: Scene,
) -> Option<PassReading> {
    let world = pass_world(Slope {
        wall: scene == Scene::Walled,
    });
    let mut rig = far_rig(&world, true, 1)?;
    let (mut frame, sun) = pass_frame(&mut rig, &world, size, ramp, hooks, scene);
    let (a, at) = (PASS_A, pass_at);
    // The phases: 5 under `Scene::Walled` a rest at the inside pose read alone (the history
    // dropped after it), 0 the rest at A, 1 the flight in, 2 the rest inside, 3 the flight
    // back, 4 the rest at A.
    let rests = match scene {
        Scene::Away => [16, FALLBACK_CAP as usize + 8, 16],
        Scene::Walled => [FADE_F + 4; 3],
    };
    let pre = if scene == Scene::Walled { rests[1] } else { 0 };
    let mut path: Vec<([f32; 3], u8)> = vec![(at(70), 5); pre];
    path.extend(std::iter::repeat_n((a, 0), rests[0]));
    path.extend((1..=70).map(|k| (at(k), 1)));
    path.extend(std::iter::repeat_n((at(70), 2), rests[1]));
    path.extend((0..70).rev().map(|k| (at(k), 3)));
    path.extend(std::iter::repeat_n((a, 4), rests[2]));
    let grid = svet_render::debug::accumulated(&frame).size();
    let light = [grid.width, grid.height];
    let mut r = PassReading {
        inside: (usize::MAX, 0, 0),
        turn_in: None,
        back: None,
        kept: (0, 0, None),
        ramp: (0, 0),
        store_direct: (0, None),
        direct: (0, None, 0.0),
        rests: [(0, 0, 0); 2],
        filtered: Vec::with_capacity(path.len()),
        lum: 0.0,
    };
    let (mut inside_lum, mut inside_n, mut direct_max) = (0.0, 0usize, 0.0f64);
    for (i, &(eye, phase)) in path.iter().enumerate() {
        let camera = svet_render::Camera {
            pitch: -0.2,
            ..camera_looking_x(if pass { eye } else { a })
        };
        frame.render_once(&rig.gpu, &camera, &LightSettings::default());
        let px = lit_pixels(&rig, &frame, size, light);
        let rest_end = match scene {
            Scene::Away => [rests[0] - 1, rests[0] + 70 + rests[1] - 1],
            Scene::Walled => [pre + rests[0] - 1, pre - 1],
        };
        if let Some(k) = rest_end.iter().position(|&e| e == i) {
            r.rests[k] = rest_reading(&px, sun);
        }
        if phase == 5 {
            if i + 1 == pre {
                frame.reset_history();
            }
            continue;
        }
        let ramp_end = SWITCH_1 + ramp;
        for x in px
            .iter()
            .filter(|x| past_s(x) && x.p[3] >= ramp_end && x.acc != [0.0; 3])
        {
            r.kept.0 += 1;
            r.kept.1 += usize::from(x.age >= FALLBACK_CAP);
            r.kept.2.get_or_insert(i);
        }
        let patch: Vec<&LitPx> = px.iter().filter(|x| on_patch(x.p)).collect();
        direct_max = direct_max.max(r.tally(i, &patch, ramp_end));
        if pass && phase == 2 {
            r.inside.0 = r.inside.0.min(patch.len());
            r.inside.1 += patch.iter().filter(|x| past_s(x)).count();
            r.inside.2 += patch.iter().filter(|x| x.acc == [0.0; 3]).count();
            inside_lum += patch.iter().map(|x| lum3(x.acc)).sum::<f64>();
            inside_n += patch.len();
        }
        let all_store = !patch.is_empty() && patch.iter().all(|x| !past_s(x));
        if pass && phase == 1 && r.turn_in.is_none() && all_store {
            r.turn_in = Some(i);
        }
        let past = !patch.is_empty() && patch.iter().all(|x| past_s(x));
        if pass && phase == 3 && r.back.is_none() && past {
            let aged = patch.iter().filter(|x| x.age > 1.0).count();
            r.back = Some((i, patch.len(), aged));
        }
    }
    r.direct.2 = direct_max / (inside_lum / inside_n.max(1) as f64);
    let pos = svet_render::debug::read_rgba32f(
        &rig.device,
        &rig.queue,
        svet_render::debug::hit_positions(&frame),
    );
    let lum = luminance(&frame.read_rgba8());
    let on: Vec<f64> = (0..lum.len())
        .filter(|&k| on_patch(pos[k]))
        .map(|k| lum[k])
        .collect();
    r.lum = on.iter().sum::<f64>() / on.len().max(1) as f64;
    println!(
        "{scene:?} {size:?} ramp {ramp} pass {pass} key_off {}: inside s (fewest patch px, reading no store, accumulated 0) {:?}; first frame in with every patch px reading the store {:?}; first frame back with the patch past s (frame, patch px, aged over 1) {:?}; past-(s + ramp) pixels keeping light (pixel-frames, aged >= {FALLBACK_CAP}, first frame) {:?}; patch ramp pixel-frames (all, accumulated 0) {:?}; patch store pixel-frames with direct not 0 (count, last frame) {:?}; patch pixel-frames with direct not 0 (count, last frame, largest direct luminance over the rest's mean accumulated) {:?}; rests' last frames (patch px, no key term, direct not 0) {:?}; last frame's patch luminance {:.6}",
        hooks.key_off,
        r.inside,
        r.turn_in,
        r.back,
        r.kept,
        r.ramp,
        r.store_direct,
        r.direct,
        r.rests,
        r.lum
    );
    print_filtered(&r.filtered);
    Some(r)
}

/// Brief 11i's bar 15 (a reading): the patch's mean filtered luminance per frame, and its
/// largest step between two frames with a patch over the series' mean.
fn print_filtered(f: &[f64]) {
    let valid: Vec<f64> = f.iter().copied().filter(|v| v.is_finite()).collect();
    let mean = valid.iter().sum::<f64>() / valid.len().max(1) as f64;
    let step = valid
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0f64, f64::max);
    let series: Vec<String> = f.iter().map(|v| format!("{v:.5}")).collect();
    println!(
        "bar 15: filtered patch mean {mean:.6}, largest step over the mean {:.4}; per frame {}",
        step / mean,
        series.join(" ")
    );
}

/// Brief 11h's bar 8 on `r`: inside `s` every patch pixel reads the store with accumulated rgb
/// over 0 (at least `min_patch` of them a frame); on the first frame back with the patch past
/// `s`, at least half its pixels took a history.
fn assert_bites(r: &PassReading, min_patch: usize) {
    assert!(
        r.inside.0 >= min_patch,
        "{} patch pixels inside s",
        r.inside.0
    );
    assert_eq!(r.inside.1, 0, "patch pixels inside s that read no store");
    assert_eq!(r.inside.2, 0, "patch pixels inside s with accumulated 0");
    let (_, n, aged) = r.back.expect("the patch lies past s on the way back");
    assert!(2 * aged >= n, "{aged} of {n} patch pixels took a history");
}

/// Asserts brief 11h's bars 8 and 9 and brief 11i's bar 13 on [`far_pass`] under
/// [`Scene::Away`] at `size` with the ramp `ramp`: bar 8 ([`assert_bites`]); on every frame
/// every hit at level 1 or more at `t >= s + ramp` has accumulated rgb 0, every patch pixel in
/// the ramp has accumulated rgb over 0 and every patch pixel has direct rgb 0.
fn assert_far_pass(size: [u32; 2], ramp: f32, min_patch: usize) -> Option<PassReading> {
    let r = far_pass(size, ramp, Default::default(), true, Scene::Away)?;
    assert_bites(&r, min_patch);
    assert_eq!(
        r.kept.0, 0,
        "far pixels past s + ramp keeping light ({} aged >= FALLBACK_CAP, first at frame {:?})",
        r.kept.1, r.kept.2
    );
    assert_eq!(
        r.ramp.1, 0,
        "patch pixel-frames in the ramp with accumulated 0 (of {})",
        r.ramp.0
    );
    assert_eq!(
        r.direct.0, 0,
        "patch pixel-frames with direct rgb not 0 ({} of them store pixels; last at {:?})",
        r.store_direct.0, r.direct.1
    );
    Some(r)
}

/// Plan 0033 brief 11h (bars 8 and 9) and brief 11i (bar 13), the gated size (160 x 90) and
/// the 64-voxel ramp: a far record keeps no light from its time in the store, and the store's
/// light has no history. After a pass from A in to a rest with the shaded patch inside `s`
/// (store pixels, accumulated over 0) and back to A, no pixel hit at level 1 or more past the
/// ramp holds accumulated light on any frame, though at least half the patch's pixels past `s`
/// took the store pixels' histories; in the ramp the store's share is the accumulated part,
/// and no patch pixel's direct part (no key term on the shaded patch) holds light.
#[test]
fn a_far_record_keeps_no_light_from_the_store_small() {
    assert_far_pass([160, 90], 64.0, 150);
}

/// [`a_far_record_keeps_no_light_from_the_store_small`] at 320 x 180 with no ramp and with the
/// 64-voxel one, then bar 10's reading printed: the patch's last-frame mean luminance after the
/// pass over that of a rest at A throughout, with the key on and under `key_off`.
#[test]
#[ignore = "soak"]
fn a_far_record_keeps_no_light_from_the_store() {
    for ramp in [0.0, 64.0] {
        if assert_far_pass([WIDTH, HEIGHT], ramp, 600).is_none() {
            return;
        }
    }
    for ramp in [0.0, 64.0] {
        for key_off in [false, true] {
            let hooks = svet_render::settings::LightHooks {
                key_off,
                ..Default::default()
            };
            let pass = far_pass([WIDTH, HEIGHT], ramp, hooks, true, Scene::Away).expect("a device");
            let rest =
                far_pass([WIDTH, HEIGHT], ramp, hooks, false, Scene::Away).expect("a device");
            println!(
                "bar 10: ramp {ramp} key_off {key_off}: the patch's luminance after the pass over the rest's {:.4}",
                pass.lum / rest.lum
            );
        }
    }
}

/// Asserts brief 11i's bar 14 on [`far_pass`] under [`Scene::Walled`] at `size` with the ramp
/// `ramp`: bar 8 ([`assert_bites`]); before the flight, at the last frame of a rest at A and of
/// one inside `s`, each with no history before it, every patch pixel has a key term and a direct rgb of 0 (the wall's shadow, as the far
/// record's key ray and the column horizon read it); on every frame every patch pixel has
/// direct rgb 0.
fn assert_no_sun(size: [u32; 2], ramp: f32, min_patch: usize) -> Option<PassReading> {
    let r = far_pass(size, ramp, Default::default(), true, Scene::Walled)?;
    assert_bites(&r, min_patch);
    for (k, &(n, no_key, lit)) in r.rests.iter().enumerate() {
        assert!(n > 0, "rest {k}: no patch pixel");
        assert_eq!(no_key, 0, "rest {k}: patch pixels with no key term, of {n}");
        assert_eq!(
            lit, 0,
            "rest {k}: patch pixels with direct rgb not 0, of {n}"
        );
    }
    assert_eq!(
        r.direct.0, 0,
        "patch pixel-frames with direct rgb not 0 (last at {:?}, largest over the accumulated {:.3})",
        r.direct.1, r.direct.2
    );
    Some(r)
}

/// Plan 0033 brief 11i (bars 12 and 14), the gated size (160 x 90) and no ramp: no sun leaks
/// into cast shadow at the seam. The patch looks at the sun from a wall's shadow; on the pass
/// from A in to a rest inside `s` and back, where its pixels turn from far records (the key
/// ray's mean in their key slot) to store pixels (the column horizon's tag) and back, no patch
/// pixel's direct part holds light on any frame, at rest or in motion.
#[test]
fn no_sun_leaks_into_cast_shadow_at_the_seam_small() {
    assert_no_sun([160, 90], 0.0, 150);
}

/// [`no_sun_leaks_into_cast_shadow_at_the_seam_small`] with the 64-voxel ramp, and at 320 x 180
/// with no ramp and with the 64-voxel one.
#[test]
#[ignore = "soak"]
fn no_sun_leaks_into_cast_shadow_at_the_seam() {
    if assert_no_sun([160, 90], 64.0, 150).is_none() {
        return;
    }
    for ramp in [0.0, 64.0] {
        assert_no_sun([WIDTH, HEIGHT], ramp, 600);
    }
}

/// How far from the edge of the [`WALL`]'s shadow on [`Slope`] a hit of [`shadow_edge`]'s band
/// lies, voxels.
const EDGE: f32 = 8.0;

/// Whether hit `p` lies on the slope within [`EDGE`] of the edge of the [`WALL`]'s shadow under
/// [`Scene::Walled`]'s sun (45 degrees up from +x): the shadow covers the slope from `x0`, where
/// the ray toward the sun clears the wall's top (`x0 / 4 + (232 - x0) = 120`), to the wall, over
/// the wall's y; its edge is the line at `x0` and the two lines along the wall's sides.
fn shadow_edge(p: [f32; 4]) -> bool {
    let x0 = 4.0 * (WALL.0[0] - WALL.1[2]) as f32 / 3.0;
    let side = WALL.1[1] as f32;
    let (x, y) = (p[0], p[1].abs());
    let along_x = (x - x0).abs() <= EDGE && y <= side + EDGE;
    let along_y = (y - side).abs() <= EDGE && (x0 - EDGE..WALL.0[0] as f32).contains(&x);
    p[3] < 1.0e30 && (p[2] - p[0] / 4.0).abs() <= 3.0 && (along_x || along_y)
}

/// The step that counts in [`far_rest_jitter`], over `M`: `ALPHA` (0.2) is a step's bound once
/// the means run.
const STILL_STEP: f64 = 0.25;

/// The first still frame from which [`far_rest_jitter`] counts a step (the eighth).
const STILL_FROM: usize = 7;

/// What [`far_rest_jitter`] read over its band: the lighting pixels that are a far record on
/// [`shadow_edge`] on every frame, those whose key slot differs between two frames, `M`, the
/// steps over [`STILL_STEP`] `M` from [`STILL_FROM`] on with the largest (its pixel and frame
/// and its size over `M`), and the mean step over `M` from it.
struct JitterReading {
    band: usize,
    unequal: usize,
    m: f64,
    over: usize,
    worst: Option<(usize, usize, f64)>,
    mean: f64,
}

/// The far rest of [`far_pass`]'s [`Scene::Walled`] rig at `size` under FSR 2 at the output
/// size (the hit pass jitters, 8 phases), no ramp: from [`PASS_A`], with no history before it,
/// `frames` still frames. Per lighting pixel on the band, the accumulated direct part's
/// luminance between two frames.
fn far_rest_jitter(size: [u32; 2], frames: usize) -> Option<JitterReading> {
    use svet_render::settings::{Fsr2Settings, UpscalerKind};
    let world = pass_world(Slope { wall: true });
    let mut rig = far_rig(&world, true, 1)?;
    let (mut frame, _) = pass_frame(
        &mut rig,
        &world,
        size,
        0.0,
        Default::default(),
        Scene::Walled,
    );
    frame.set_upscaler_kind(UpscalerKind::Fsr2(Fsr2Settings::default()));
    let grid = svet_render::debug::accumulated(&frame).size();
    let light = [grid.width, grid.height];
    let camera = svet_render::Camera {
        pitch: -0.2,
        ..camera_looking_x(PASS_A)
    };
    // Per lighting pixel and frame: on the band, the direct luminance, the key slot's bits (the
    // visibility pair's g: a far record's horizon from its jittered hit, with no ray cast).
    let mut series: Vec<Vec<(bool, f64, u32)>> = Vec::with_capacity(frames);
    for _ in 0..frames {
        frame.render_once(&rig.gpu, &camera, &LightSettings::default());
        let px = lit_pixels(&rig, &frame, size, light);
        let pair = svet_render::debug::read_rgba16f(
            &rig.device,
            &rig.queue,
            svet_render::debug::visibility_pair(&frame),
        );
        series.push(
            px.iter()
                .enumerate()
                .map(|(i, x)| {
                    (
                        past_s(x) && shadow_edge(x.p),
                        lum3(x.direct),
                        pair[i][1].to_bits(),
                    )
                })
                .collect(),
        );
    }
    let band: Vec<usize> = (0..series[0].len())
        .filter(|&i| series.iter().all(|f| f[i].0))
        .collect();
    let m = band
        .iter()
        .flat_map(|&i| series.iter().map(move |f| f[i].1))
        .fold(0.0f64, f64::max);
    let unequal = band
        .iter()
        .filter(|&&i| series.iter().any(|f| f[i].2 != series[0][i].2))
        .count();
    let (mut over, mut worst, mut sum, mut n) = (0, None::<(usize, usize, f64)>, 0.0, 0usize);
    for k in STILL_FROM.max(1)..frames {
        for &i in &band {
            let step = (series[k][i].1 - series[k - 1][i].1).abs() / m.max(f64::MIN_POSITIVE);
            sum += step;
            n += 1;
            over += usize::from(step > STILL_STEP);
            if worst.is_none_or(|w| step > w.2) {
                worst = Some((i, k, step));
            }
        }
    }
    let r = JitterReading {
        band: band.len(),
        unequal,
        m,
        over,
        worst,
        mean: sum / n.max(1) as f64,
    };
    println!(
        "{size:?} {frames} still frames under the jitter: band px {}, unequal key slots {}, M {:.6}; from frame {STILL_FROM} steps over {STILL_STEP} M {} (largest: lighting px, frame, step over M {:?}); mean step over M {:.6}",
        r.band, r.unequal, r.m, r.over, r.worst, r.mean
    );
    Some(r)
}

/// Asserts brief 11j's bar 19 on [`far_rest_jitter`] at `size` over `frames`: at least 16 band
/// pixels, one or more with unequal key slots, and from the eighth still frame no step over
/// 0.25 `M`.
fn assert_still_under_jitter(size: [u32; 2], frames: usize) {
    let Some(r) = far_rest_jitter(size, frames) else {
        return;
    };
    assert!(r.band >= 16, "{} band pixels", r.band);
    assert!(r.unequal >= 1, "no band pixel's key slot moves");
    assert!(r.m > 0.0, "no direct light on the band");
    assert_eq!(
        r.over, 0,
        "steps over {STILL_STEP} M from frame {STILL_FROM} (largest {:?})",
        r.worst
    );
}

/// Plan 0033 brief 11j (bar 19), the gated arm (160 x 90, 24 frames): a far rest is still under
/// the upscaler's jitter. With the Walled rig's camera still at A under FSR 2, the
/// far records on the band along the wall's shadow edge (whose key slot, the horizon read from
/// the jittered hit, moves with the jitter) step by at most 0.25 of the band's largest direct luminance from the eighth frame:
/// the direct part's and the key's means run while the view is still.
#[test]
fn a_far_rest_is_still_under_the_jitter_small() {
    assert_still_under_jitter([160, 90], 24);
}

/// [`a_far_rest_is_still_under_the_jitter_small`] over 64 frames (every key mean to 57 samples
/// and eight passes of the jitter's 8 phases).
#[test]
#[ignore = "soak"]
fn a_far_rest_is_still_under_the_jitter() {
    assert_still_under_jitter([160, 90], 64);
}

/// Plan 0033 Phase 6's far wall: x 4000..4200, |y| < 2000, z 0..1000 voxels, aligned to every
/// level's cells.
const FAR_WALL: ([i32; 3], [i32; 3]) = ([4000, -2000, 0], [4200, 2000, 1000]);

/// `r_full` 4 and `r_clip` 22: level 1 from 128 voxels (the hard switch at 96), `s_2` 2560,
/// `s_3` 5120 and the far limit `(22 - 2) 64 8` = 10 240.
const WALL_SWITCH: [f32; 4] = [SWITCH_1, 2560.0, 5120.0, 10240.0];

/// The plane with [`FAR_WALL`], the near store over [`NEAR`] and the three levels generated
/// over what the views and the horizon toward +x cross: |y| under 1024 voxels, x from the eye
/// to each level's window's end (`r_clip` 22) and z to the wall's top.
fn wall_world() -> World {
    wall_world_from([-4, -2, -1])
}

/// [`wall_world`] with each level's clip chunks generated from x `west[k - 1]` (its chunks).
fn wall_world_from(west: [i32; 3]) -> World {
    let source = PlaneBoxSource::new(GROUND).with_box(FAR_WALL.0, FAR_WALL.1, GROUND);
    let world = World::generate(ChunkExtent::new(NEAR.0, NEAR.1), &source, &cave_table());
    for (k, lo, hi) in [
        (1, [west[0], -8, -1], [23, 8, 8]),
        (2, [west[1], -4, -1], [23, 4, 4]),
        (3, [west[2], -2, -1], [21, 2, 2]),
    ] {
        world.generate_clip(k, ChunkExtent::new(lo, hi), MipRule::Half, &source, 4);
    }
    world
}

/// The sun's direction `el` degrees up from +x.
fn sun_from_x(el: f32) -> [f32; 3] {
    let e = el.to_radians();
    [e.cos(), 0.0, e.sin()]
}

/// `rig`'s frame under the sun `el` degrees up from +x (no moon), the lamp off, manual
/// exposure, the far normal's default band (so a face of a voxel under 6 pixels takes the far
/// estimate), its history dropped and its sun term computed.
fn set_sun(rig: &mut FarRig, el: f32) {
    set_sun_dir(rig, sun_from_x(el));
}

/// [`set_sun`] with the sun toward the unit `dir`; the tiles the drain wrote.
fn set_sun_dir(rig: &mut FarRig, dir: [f32; 3]) -> u32 {
    use svet_render::settings::LookSettings;
    rig.frame.set_look(LookSettings {
        far_normal: LookSettings::DEFAULT_FAR_NORMAL,
        ..LookSettings::default()
    });
    rig.frame.set_lighting(svet_render::settings::Lighting {
        lamp: false,
        exposure: svet_render::exposure::Exposure::Manual(4.0),
        ..svet_render::settings::Lighting::default()
    });
    turn_sun(rig, dir);
    rig.frame.reset_history();
    // The sun term run to empty, as the loader's far stage runs it (ADR-0112).
    let run = rig.frame.drain_sun_terms(&rig.gpu, EYE);
    println!("sun {dir:?}: sun term drained {run:?}");
    run.tiles
}

/// The sky of `rig`'s frame with the sun toward the unit `dir` (no moon), and nothing else
/// changed: no history dropped, no sun term computed.
fn turn_sun(rig: &mut FarRig, dir: [f32; 3]) {
    use svet_render::sky::{Body, SUN_ANGULAR_RADIUS, Sky};
    let body = |direction, illuminance| Body {
        direction,
        illuminance,
        angular_radius: SUN_ANGULAR_RADIUS,
    };
    rig.frame.set_sky(Some(Sky {
        altitude_zero_z: 0.0,
        ..Sky::new(body(dir, [1.0; 3]), body([-1.0, 0.0, -0.2], [0.0; 3]))
    }));
}

/// The key slot's value (`pair.wgsl`'s `key_slot_decode`): a mean in 0..1, a record as
/// `-1 - v`, the horizon as `2 + v`, a fade as `4 + v`; `None` between them.
fn key_slot(y: f32) -> Option<f32> {
    let e = 1.0 / 512.0;
    [(0.0, false), (-2.0, true), (2.0, false), (4.0, false)]
        .into_iter()
        .find(|&(lo, _)| y >= lo - e && y <= lo + 1.0 + e)
        .map(|(lo, record)| if record { -1.0 - y } else { y - lo }.clamp(0.0, 1.0))
}

/// One pixel of a frame of [`key_frame`]: its hit, normal and level, and its key slot's raw
/// value.
struct KeyPx {
    p: [f32; 4],
    n: [f32; 3],
    level: u16,
    found: bool,
    slot: f32,
}

/// `frames` frames of `rig` from `camera` (the lighting at the full size), the last one's
/// pixels.
fn key_frame(rig: &mut FarRig, camera: &svet_render::Camera, frames: usize) -> Vec<KeyPx> {
    for _ in 0..frames {
        rig.frame
            .render_once(&rig.gpu, camera, &LightSettings::default());
    }
    let (d, q) = (&rig.device, &rig.queue);
    let pos = svet_render::debug::read_rgba32f(d, q, svet_render::debug::hit_positions(&rig.frame));
    let info = svet_render::debug::read_rgba16u(d, q, svet_render::debug::hit_records(&rig.frame));
    let pair =
        svet_render::debug::read_rgba16f(d, q, svet_render::debug::visibility_pair(&rig.frame));
    assert_eq!(pos.len(), pair.len(), "the lighting at the full size");
    pos.iter()
        .zip(&info)
        .zip(&pair)
        .map(|((p, r), g)| KeyPx {
            p: *p,
            n: svet_render::test_support::octa16_normal(r[0], r[1]),
            level: (r[3] >> 7) & 3,
            found: r[3] & 1 != 0,
            slot: g[1],
        })
        .collect()
}

/// The rig of [`wall_world`]: levels 1 to 3 placed around the eye at `r_clip` 22, drawn when
/// `on`, under the sun `el` degrees up from +x.
fn wall_rig(world: &World, on: bool, el: f32) -> Option<FarRig> {
    let place = Place {
        focus: VoxelCoord(EYE.map(|v| v as i32)),
        levels: 3,
        clip_window: 22,
        clip_records: 2048,
        budget: 256 << 20,
    };
    let mut rig = rig_at(world, on, &place, WALL_SWITCH)?;
    set_sun(&mut rig, el);
    Some(rig)
}

/// The eye looking +x and down at the ground before it.
fn ground_camera() -> svet_render::Camera {
    svet_render::Camera {
        pitch: -0.4,
        ..camera_looking_x(EYE)
    }
}

/// The key visibility of every ground pixel (z = 0, normal +z) with hit x in [0, 500): the
/// pixel's level and its decoded slot.
fn ground_keys(px: &[KeyPx]) -> Vec<(u16, Option<f32>)> {
    px.iter()
        .filter(|x| {
            x.found
                && (0.0..500.0).contains(&x.p[0])
                && x.p[2].abs() < 1e-3
                && near(x.n, [0.0, 0.0, 1.0])
        })
        .map(|x| (x.level, key_slot(x.slot)))
        .collect()
}

/// Plan 0033 Phase 6 bar 1: a far wall shadows the ground at the camera. The wall's top stands
/// over the ground from x = 4000 - 1000 / tan(el): from -1671 at 10 degrees, from 2268 at 30.
/// So every ground pixel with hit x in [0, 500), near or far, reads a key visibility of 0 at 10
/// degrees, and non-zero at 30 degrees and at 10 with the far field off. The wall is 200 voxels
/// thick, under the last steps' spacing: a march that steps over it reads it lit.
#[test]
fn a_far_wall_shadows_the_ground_at_the_camera() {
    let world = wall_world();
    for (on, el, shadowed) in [
        (true, 10.0, true),
        (true, 30.0, false),
        (false, 10.0, false),
    ] {
        let Some(mut rig) = wall_rig(&world, on, el) else {
            return;
        };
        let keys = ground_keys(&key_frame(&mut rig, &ground_camera(), 2));
        let by_level = (0..4u16)
            .map(|k| keys.iter().filter(|x| x.0 == k).count())
            .collect::<Vec<_>>();
        let lit = keys.iter().filter(|x| x.1.is_some_and(|v| v > 0.0)).count();
        let none = keys.iter().filter(|x| x.1.is_none()).count();
        println!(
            "far field {on}, sun {el}: ground px in x 0..500 {} (by level {by_level:?}), lit {lit}, no key slot {none}",
            keys.len()
        );
        assert!(keys.len() > 2000, "{} ground pixels", keys.len());
        assert_eq!(none, 0, "ground pixels with no key slot");
        if on {
            assert!(by_level[1] > 500, "level-1 ground pixels {by_level:?}");
        }
        if shadowed {
            assert_eq!(lit, 0, "lit ground pixels of {}", keys.len());
        } else {
            assert_eq!(lit, keys.len(), "lit ground pixels");
        }
    }
}

/// [`a_far_top_face_does_not_shadow_itself`]'s vertical field of view, radians: the top's
/// 0.0059 rad over about half the rows.
const TOP_VFOV: f32 = 0.012;

/// Plan 0033 Phase 6 bar 2: a far top face does not shadow itself. From (0.5, 0.5, 1500.5)
/// looking at [`FAR_WALL`]'s top (z = 1000, normal +z, level-2 hits) under the sun 10 degrees
/// up from +x, every top pixel is lit. The top spans 0.0059 rad of pitch from there (500.5 over
/// 4000 to 4200 voxels), under one row at the rig's field of view, so the view narrows to
/// [`TOP_VFOV`] about the top's centre.
#[test]
fn a_far_top_face_does_not_shadow_itself() {
    let world = wall_world();
    let Some(mut rig) = wall_rig(&world, true, 10.0) else {
        return;
    };
    let eye = [0.5, 0.5, 1500.5];
    let camera = svet_render::Camera {
        pitch: -(500.5f32 / 4099.5).atan(),
        vfov: TOP_VFOV,
        ..camera_looking_x(eye)
    };
    let px = key_frame(&mut rig, &camera, 2);
    let top: Vec<&KeyPx> = px
        .iter()
        .filter(|x| x.found && (x.p[2] - 1000.0).abs() < 1e-3 && x.n[2] > 0.99)
        .collect();
    let levels = (0..4u16)
        .map(|k| top.iter().filter(|x| x.level == k).count())
        .collect::<Vec<_>>();
    let lit = top
        .iter()
        .filter(|x| key_slot(x.slot).is_some_and(|v| v > 0.0))
        .count();
    println!("top pixels {} (by level {levels:?}), lit {lit}", top.len());
    assert!(top.len() > 500, "{} top pixels", top.len());
    assert_eq!(levels[2], top.len(), "every top pixel a level-2 hit");
    assert_eq!(lit, top.len(), "lit top pixels");
}

/// Plan 0033 Phase 6 bar 3: the probe rays walk no clip level. In Phase 1's scene with the lamp
/// and its bounce on, the probe volume's bytes are equal with level 1 resident and drawn and
/// with no clip level.
#[test]
fn probe_rays_walk_no_clip_level() {
    let world = far_world();
    let mut volumes = Vec::new();
    for levels in [1u8, 0] {
        let Some(mut rig) = far_rig(&world, true, levels) else {
            return;
        };
        rig.frame.set_lighting(svet_render::settings::Lighting {
            lamp: true,
            lamp_bounce: true,
            lamp_reach: 0.0,
            ..rig.frame.lighting()
        });
        let camera = svet_render::Camera {
            pitch: -0.4,
            ..camera_looking_x(EYE)
        };
        for _ in 0..8 {
            rig.frame
                .render_once(&rig.gpu, &camera, &LightSettings::at_eye());
        }
        let data = rig.frame.probes().data();
        let bytes = svet_render::debug::read_buffer(&rig.device, &rig.queue, data, 0, data.size());
        let traced = svet_render::debug::traced_probe_rays(&rig.frame);
        println!(
            "levels {levels}: probe bytes {}, non-zero {}, rays traced {traced}",
            bytes.len(),
            bytes.iter().filter(|&&b| b != 0).count()
        );
        assert!(traced > 0, "no probe ray traced");
        volumes.push(bytes);
    }
    assert!(
        volumes[0] == volumes[1],
        "the probe volume with level 1 against none"
    );
}

/// Plan 0033 Phase 6 bars 4 and 5: in bar 1's scene under the sun 10 degrees up with the store
/// baked and counted, no face misses it and every clip pixel's emissive sample is 0; at the still
/// camera two consecutive frames' key slots are bit-equal on every far record (the horizon
/// over the column tiles, no ray and no history).
#[test]
fn far_keys_are_still_and_the_store_rule_holds_with_the_sky() {
    let world = wall_world();
    let Some(mut rig) = wall_rig(&world, true, 10.0) else {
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
    let camera = ground_camera();
    let a = key_frame(&mut rig, &camera, 2);
    let stats = rig.frame.light().read_store_stats();
    let light = svet_render::debug::read_float(
        &rig.device,
        &rig.queue,
        svet_render::debug::irradiance(&rig.frame),
    );
    let b = key_frame(&mut rig, &camera, 1);
    let mut far = 0;
    for (i, x) in b.iter().enumerate() {
        if x.found && x.level > 0 {
            far += 1;
            assert_eq!(
                [light[i][0], light[i][1], light[i][2]],
                [0.0; 3],
                "pixel {i}'s emissive sample"
            );
        }
    }
    let far_differ = a
        .iter()
        .zip(&b)
        .filter(|(x, y)| x.found && x.level > 0 && x.slot.to_bits() != y.slot.to_bits())
        .count();
    let differ = a
        .iter()
        .zip(&b)
        .filter(|(x, y)| x.slot.to_bits() != y.slot.to_bits())
        .count();
    println!(
        "missing {}, far pixels {far}, far key slots differing {far_differ}, all key slots differing {differ}",
        stats.missing
    );
    assert_eq!(stats.missing, 0, "store_missing");
    assert!(far > 1000, "{far} far pixels");
    assert_eq!(
        far_differ, 0,
        "far key slots differing between two still frames"
    );
}

/// Plan 0033 Phase 6 bar 6's ground plane with a wall at x 576..640, |y| < 2000, z 0..640
/// inside the mirror window, no clip level: the near store over x -6..11, y -2..2, z -1..10
/// chunks.
fn near_wall_world() -> World {
    let source = PlaneBoxSource::new(GROUND).with_box([576, -2000, 0], [640, 2000, 640], GROUND);
    World::generate(
        ChunkExtent::new([-6, -2, -1], [11, 2, 10]),
        &source,
        &cave_table(),
    )
}

/// Plan 0033 Phase 6 bar 6: a caster past 512 voxels shadows inside the window. The ground
/// pixels with hit x in [0, 60) see the wall's top edge at a tangent of 1.11 to 1.24: their key
/// visibility (the column horizon: the camera stands back, so each face is under 6 pixels)
/// reads 0 on all of them under the sun 45 degrees up from +x and non-zero on all at 55 degrees
/// (1.43). A tangent read at the step's distance (796) reads 0.80; the march to 512 voxels
/// reads none.
#[test]
fn a_caster_past_512_voxels_shadows_inside_the_window() {
    let world = near_wall_world();
    let place = Place {
        focus: VoxelCoord(EYE.map(|v| v as i32)),
        levels: 0,
        clip_window: 0,
        clip_records: 0,
        budget: 256 << 20,
    };
    let camera = svet_render::Camera {
        pitch: -0.6,
        ..camera_looking_x([-40.5, 0.5, 40.5])
    };
    for (el, shadowed) in [(45.0, true), (55.0, false)] {
        let Some(mut rig) = rig_at(&world, false, &place, [f32::MAX; 4]) else {
            return;
        };
        set_sun(&mut rig, el);
        let px = key_frame(&mut rig, &camera, 2);
        let ground: Vec<&KeyPx> = px
            .iter()
            .filter(|x| {
                x.found
                    && (0.0..60.0).contains(&x.p[0])
                    && x.p[2].abs() < 1e-3
                    && near(x.n, [0.0, 0.0, 1.0])
            })
            .collect();
        let horizon = ground
            .iter()
            .filter(|x| (2.0..=3.0).contains(&x.slot))
            .count();
        let lit = ground
            .iter()
            .filter(|x| key_slot(x.slot).is_some_and(|v| v > 0.0))
            .count();
        println!(
            "sun {el}: ground px in x 0..60 {}, horizon-tagged {horizon}, lit {lit}",
            ground.len()
        );
        assert!(ground.len() > 200, "{} ground pixels", ground.len());
        assert_eq!(
            horizon,
            ground.len(),
            "every pixel's key the column horizon"
        );
        if shadowed {
            assert_eq!(lit, 0, "lit ground pixels at {el} degrees");
        } else {
            assert_eq!(lit, ground.len(), "lit ground pixels at {el} degrees");
        }
    }
}

/// Plan 0033 brief 7b bar 3's ramp: rock under `z = x - 64` over x 64..2048 with |y| under 512
/// (a 45 degree face toward -x), a plateau at z 1984 past it, and the plane `z < 0` everywhere.
#[derive(Clone, Copy)]
struct Ramp;

impl Ramp {
    fn solid(v: [i32; 3]) -> bool {
        v[2] < 0 || ((-512..512).contains(&v[1]) && v[0] >= 64 && v[2] < v[0].min(2048) - 64)
    }

    /// The one material of the full chunk at `lo` when it has one.
    fn plain(lo: [i32; 3]) -> Option<MaterialId> {
        let hi = lo.map(|v| v + 63);
        let across = lo[1] >= -512 && hi[1] < 512;
        let off = lo[1] >= 512 || hi[1] < -512 || hi[0] < 64;
        if hi[2] < 0 || (across && lo[0] >= 64 && hi[2] < lo[0].min(2048) - 64) {
            Some(GROUND)
        } else if lo[2] >= 0 && (off || lo[2] >= hi[0].min(2048) - 64) {
            Some(svet_world::AIR)
        } else {
            None
        }
    }
}

impl svet_world::WorldSource for Ramp {
    fn chunk(&self, coord: svet_world::ChunkCoord, out: &mut svet_world::layout::Chunk) {
        svet_world::FnSource(|v| {
            if Self::solid(v) {
                GROUND
            } else {
                svet_world::AIR
            }
        })
        .chunk(coord, out);
    }

    fn coarse_chunk(
        &self,
        at: svet_world::lod::ClipCoord,
        rule: MipRule,
        out: &mut svet_world::layout::Chunk,
    ) -> svet_world::lod::ClipFill {
        for full in at.full_chunks().coords() {
            match Self::plain(full.min_voxel().0) {
                Some(m) => svet_world::lod::write_uniform(out, at, full, m),
                None => {
                    let mut chunk = svet_world::layout::Chunk::default();
                    self.chunk(full, &mut chunk);
                    let mips = svet_world::lod::ChunkMips::build_with(&chunk, rule);
                    svet_world::lod::write_mips(out, at, full, &mips);
                }
            }
        }
        svet_world::lod::ClipFill::Cells
    }
}

/// The eye of bar 3: 20 voxels over the ramp at x 150, so the window holds the ramp to about
/// x 245 and level 1 (from 128 voxels on) the rest.
const RAMP_EYE: [f32; 3] = [150.5, 0.5, 106.5];

/// The prefiltered store's mip-0 texels' bytes (brief 7e re-points the term's readers at the
/// store): the near map's, then the levels' three layers.
fn term_bytes(rig: &FarRig) -> Vec<u8> {
    let [near, levels, _] = svet_render::debug::sun_store_textures(&rig.gpu);
    [near, levels]
        .into_iter()
        .flat_map(|t| svet_render::debug::read_rgba32u_mip(&rig.device, &rig.queue, t, 0))
        .flat_map(|t| t.into_iter().flat_map(u32::to_le_bytes))
        .collect()
}

/// Plan 0033 brief 7b bar 3: the sun term is still under the jitter. On [`Ramp`] with the
/// window and level 1 at `r_full` 4, the sun 30 degrees up on the -x side and the camera still
/// at [`RAMP_EYE`] under FSR 2 (the hit pass jitters), over 16 frames the term textures' bytes
/// are equal and the pass writes 0 tiles; every clip pixel, and every window pixel at the far
/// normal's weight 1 (a voxel at most the band's 4 pixels) whose key slot is the horizon's,
/// with hit x in [200, 1900) and |y| under 400, holds visibility 1 (a clip pixel: the store's
/// lit value within 0.01 of 0.966, brief 7e) and a cosine on the sun within 0.01 of 0.966 (the
/// face's normal `(-1, 0, 1) / sqrt 2` on `(-cos 30, 0, sin 30)`); a pixel selected in every
/// frame holds one normal, bit for bit, in all 16. The bytes are the store's (brief 7e).
#[test]
fn the_sun_term_is_still_under_jitter() {
    use svet_render::settings::{Fsr2Settings, UpscalerKind};
    let world = World::generate(
        ChunkExtent::new([-4, -4, -1], [4, 4, 3]),
        &Ramp,
        &cave_table(),
    );
    world.generate_clip(
        1,
        ChunkExtent::new([-2, -4, -1], [17, 4, 16]),
        MipRule::Half,
        &Ramp,
        4,
    );
    let place = Place {
        focus: VoxelCoord(RAMP_EYE.map(|v| v as i32)),
        levels: 1,
        clip_window: CLIP_WINDOW,
        clip_records: 4096,
        budget: 256 << 20,
    };
    let Some(mut rig) = rig_at(&world, true, &place, [SWITCH_1, f32::MAX, f32::MAX, 1.0e9]) else {
        return;
    };
    let e = 30f32.to_radians();
    let sun = [-e.cos(), 0.0, e.sin()];
    let _ = set_sun_dir(&mut rig, sun);
    rig.frame
        .set_upscaler_kind(UpscalerKind::Fsr2(Fsr2Settings::default()));
    let camera = svet_render::Camera {
        pitch: 0.55,
        ..camera_looking_x(RAMP_EYE)
    };
    let bytes0 = term_bytes(&rig);
    let size = rig.frame.internal_size();
    let tan_x = 35f32.to_radians().tan() * size[0] as f32 / size[1] as f32;
    let want = (2f32.sqrt() / 2.0) * (e.cos() + e.sin());
    let mut picked: Vec<Vec<Option<(u32, u32)>>> = Vec::new();
    let (mut clip, mut window, mut written) = (0usize, 0usize, 0u32);
    for f in 0..16 {
        let px = key_frame(&mut rig, &camera, 1);
        written += svet_render::debug::sun_term_run(&rig.frame).tiles;
        let mut frame = Vec::with_capacity(px.len());
        for x in &px {
            let on = x.found && (200.0..1900.0).contains(&x.p[0]) && x.p[1].abs() < 400.0;
            let span = size[0] as f32 / (2.0 * tan_x * x.p[3].max(1e-3));
            let horizon = (2.0..=3.0).contains(&x.slot);
            let pick = on && (x.level > 0 || (horizon && span <= 4.0));
            if !pick {
                frame.push(None);
                continue;
            }
            if x.level > 0 {
                clip += 1;
            } else {
                window += 1;
            }
            let v = key_slot(x.slot);
            let cos = x.n[0] * sun[0] + x.n[1] * sun[1] + x.n[2] * sun[2];
            if x.level > 0 {
                // A clip pixel's slot holds the store's lit value: visibility 1 times the
                // cosine (brief 7e).
                let lit = v.expect("a key slot");
                assert!(
                    (lit - want).abs() <= 0.01,
                    "frame {f}: a picked clip pixel's lit value {lit}, slot {}",
                    x.slot
                );
            } else {
                assert_eq!(
                    v,
                    Some(1.0),
                    "frame {f}: a picked pixel's visibility, slot {}",
                    x.slot
                );
            }
            assert!(
                (cos - want).abs() <= 0.01,
                "frame {f}: a picked pixel's cosine {cos} (normal {:?}, level {})",
                x.n,
                x.level
            );
            frame.push(Some((x.n[0].to_bits(), x.n[2].to_bits())));
        }
        picked.push(frame);
    }
    let every: Vec<usize> = (0..picked[0].len())
        .filter(|&i| picked.iter().all(|f| f[i].is_some()))
        .collect();
    let moved = every
        .iter()
        .filter(|&&i| picked.iter().any(|f| f[i] != picked[0][i]))
        .count();
    println!(
        "ramp: internal {size:?}, picked clip px {clip}, window px {window} over 16 frames; in every frame {}, normal moved {moved}; tiles written {written}",
        every.len()
    );
    assert!(clip > 16 * 100, "{clip} clip pixels over 16 frames");
    assert!(window > 16 * 20, "{window} window pixels over 16 frames");
    assert_eq!(written, 0, "the pass's tiles at a still sun");
    assert_eq!(moved, 0, "pixels whose normal moved over the 16 frames");
    assert!(
        term_bytes(&rig) == bytes0,
        "the term's bytes over 16 frames"
    );
}

/// The visible fraction (0..63 over 63) of the store at world column `x` of `layer`, from
/// `bytes` ([`term_bytes`]); `None` where the layer does not hold it.
fn term_vis(rig: &FarRig, bytes: &[u8], layer: u8, x: [i32; 2]) -> Option<u32> {
    let v = term_texel(rig, bytes, layer, x)?;
    assert_eq!(v & 1, 1, "layer {layer} column {x:?}: not computed");
    Some((v >> 1) & 0x3F)
}

/// Per layer, the visibilities of the resident cells on the row y = 0 with x in `range` (a map
/// cell's step), as (cells, cells at `want`).
fn term_row(
    rig: &FarRig,
    bytes: &[u8],
    range: std::ops::Range<i32>,
    want: u32,
) -> [(usize, usize); 4] {
    let mut out = [(0, 0); 4];
    for (layer, o) in out.iter_mut().enumerate() {
        let step = 2 << layer;
        for x in range.clone().step_by(step) {
            if let Some(v) = term_vis(rig, bytes, layer as u8, [x, 0]) {
                o.0 += 1;
                o.1 += usize::from(v == want);
            }
        }
    }
    out
}

/// Frames of `rig` from `camera` until the sun term's pass writes no tile: the tiles written
/// and the frames that wrote some.
fn run_term_out(rig: &mut FarRig, camera: &svet_render::Camera) -> (u32, u32) {
    let (mut tiles, mut frames) = (0, 0);
    loop {
        rig.frame
            .render_once(&rig.gpu, camera, &LightSettings::default());
        let n = svet_render::debug::sun_term_run(&rig.frame).tiles;
        if n == 0 {
            return (tiles, frames);
        }
        tiles += n;
        frames += 1;
    }
}

/// Bar 5's ledge: one level-1 cell (2 voxels) deep at x [192, 256), |y| under 64, on the wall
/// scene's ground, where level 1 draws it.
const LEDGE: ([i32; 3], [i32; 3]) = ([192, -64, 0], [256, 64, 2]);

/// The range `[lo, hi]` of the lit values the store's cells a read at up-face hit `p` (`dist`
/// voxels along its ray, `fp` voxels a lighting pixel) can mix, under the sun toward `l`: the
/// 2 by 2 taps of `lit_layer` in the footprint's layer and the next coarser (`lit_read`'s
/// octave), each tap's up class its fraction times the cosine, each wall with area anything
/// from 0 to its fraction times its cosine (`store_frac` by the line). `None` where a tap is not
/// held or not computed.
fn ledge_range(
    rig: &FarRig,
    texels: &[Vec<[u32; 4]>; 4],
    p: [f32; 3],
    first: u32,
    fp: f32,
    l: [f32; 3],
) -> Option<(f32, f32)> {
    let u = (fp / 2.0).log2();
    let lay = (u.ceil().max(first as f32) as u32).min(3);
    let dot = |a: [f32; 3]| (a[0] * l[0] + a[1] * l[1] + a[2] * l[2]).max(0.0);
    let (mut lo, mut hi) = (f32::MAX, f32::MIN);
    for layer in lay..=(lay + 1).min(3) {
        let e = (2u32 << layer) as f32;
        let b = [0, 1].map(|a| ((p[a] / e) - 0.5).floor() as i32);
        for i in 0..4 {
            let c = [b[0] + (i & 1), b[1] + (i >> 1)];
            let t = store_at(rig, texels, layer as u8, c.map(|v| v * e as i32))?;
            let (found, frac, _, g) = store_unpack(t);
            if !found {
                return None;
            }
            let up = frac * dot(g.up);
            (lo, hi) = (lo.min(up), hi.max(up));
            for k in 0..4 {
                if g.area[k] > 0.0 {
                    (lo, hi) = (lo.min(0.0), hi.max(frac * dot(g.walls[k])));
                }
            }
        }
    }
    Some((lo, hi))
}

/// Plan 0033 brief 7e bar 5, the store's read under the jitter. On the wall scene with
/// [`LEDGE`], under FSR 2's jitter and the key 30 degrees up from +x, every level-1 up-face
/// pixel over the ledge and the ground a level cell around it reads, at each of 16 jitter
/// phases, a lit value inside the range of the cells its read covers ([`ledge_range`]), and
/// between two phases where its hit stays on the same face and shifts by half a map cell of its
/// layer or less moves by at most that range times the shift in cells (x plus y) plus the footprint's octave and face
/// mixes (twice the change of `log2` of the footprint), each side within the key slot's step
/// (1/256). Enough pixels straddle the lip (a range of 0.1 or more) to bite.
#[test]
fn the_store_read_is_bilinear_under_jitter() {
    use svet_render::settings::{Fsr2Settings, UpscalerKind};
    let source = PlaneBoxSource::new(GROUND)
        .with_box(FAR_WALL.0, FAR_WALL.1, GROUND)
        .with_box(LEDGE.0, LEDGE.1, GROUND);
    let world = World::generate(ChunkExtent::new(NEAR.0, NEAR.1), &source, &cave_table());
    for (k, lo, hi) in [
        (1, [-24, -8, -1], [23, 8, 8]),
        (2, [-12, -4, -1], [23, 4, 4]),
        (3, [-6, -2, -1], [21, 2, 2]),
    ] {
        world.generate_clip(k, ChunkExtent::new(lo, hi), MipRule::Half, &source, 4);
    }
    let place = Place {
        focus: VoxelCoord(EYE.map(|v| v as i32)),
        levels: 3,
        clip_window: 22,
        clip_records: 2048,
        budget: 256 << 20,
    };
    let Some(mut rig) = rig_at(&world, true, &place, WALL_SWITCH) else {
        return;
    };
    let l = sun_from_x(30.0);
    set_sun(&mut rig, 30.0);
    rig.frame
        .set_upscaler_kind(UpscalerKind::Fsr2(Fsr2Settings::default()));
    // Over the ledge from 160 voxels up, so a jitter phase moves a hit by about half a
    // level-1 map cell rather than the several a grazing view moves it.
    let camera = svet_render::Camera {
        pitch: -0.6,
        ..camera_looking_x([EYE[0], EYE[1], 160.5])
    };
    let texels = store_texels(&rig);
    let size = rig.frame.internal_size();
    let tan_x = 35f32.to_radians().tan() * size[0] as f32 / size[1] as f32;
    let q = 1.0 / 256.0;
    let on = |x: &KeyPx| {
        let z = x.p[2].round();
        x.found
            && x.level == 1
            && (x.p[2] - z).abs() < 1e-3
            && (z == 0.0 || z == 2.0)
            && (LEDGE.0[0] - 8) as f32 <= x.p[0]
            && x.p[0] < (LEDGE.1[0] + 8) as f32
            && x.p[1].abs() < (LEDGE.1[1] + 8) as f32
    };
    // Per pixel of the last phase: its hit, lit value, cells' range and footprint.
    type Read = ([f32; 4], f32, f32, f32);
    let mut prev: Vec<Option<Read>> = Vec::new();
    let (mut read, mut pairs, mut lip, mut worst) = (0usize, 0usize, 0usize, 0f32);
    for f in 0..16 {
        let px = key_frame(&mut rig, &camera, 1);
        let scale = ((size[0] * size[1]) as f32 / px.len() as f32).sqrt();
        let mut now = Vec::with_capacity(px.len());
        for x in &px {
            if !on(x) {
                now.push(None);
                continue;
            }
            let fp = x.p[3] * 2.0 * tan_x / size[0] as f32 * scale;
            let lit = key_slot(x.slot).expect("a key slot");
            let (lo, hi) = ledge_range(&rig, &texels, [x.p[0], x.p[1], x.p[2]], 1, fp, l)
                .unwrap_or_else(|| panic!("frame {f}: a tap not held at {:?}", x.p));
            assert!(
                lo - q <= lit && lit <= hi + q,
                "frame {f}: lit {lit} at {:?} outside its cells' range [{lo}, {hi}]",
                x.p
            );
            read += 1;
            if hi - lo >= 0.1 {
                lip += 1;
            }
            now.push(Some((x.p, lit, hi - lo, fp)));
        }
        for (a, b) in prev.iter().zip(&now) {
            let (Some(a), Some(b)) = (a, b) else {
                continue;
            };
            let u = (a.3 / 2.0).log2().ceil().max(1.0) as u32;
            let e = (2u32 << u.min(3)) as f32;
            let shift = ((b.0[0] - a.0[0]).abs() + (b.0[1] - a.0[1]).abs()) / e;
            if a.0[2] != b.0[2] || shift > 0.5 {
                continue;
            }
            let octave = 2.0 * ((b.3 / a.3).log2()).abs();
            let range = a.2.max(b.2);
            let moved = (b.1 - a.1).abs();
            let bound = range * (shift + octave) + 2.0 * q;
            worst = worst.max(moved / bound);
            assert!(
                moved <= bound,
                "frame {f}: lit moved {moved} at {:?} -> {:?} over its bound {bound} (range {range}, \
                 shift {shift} cells)",
                a.0,
                b.0
            );
            pairs += 1;
        }
        prev = now;
    }
    println!(
        "ledge: {read} reads, {lip} on the lip, {pairs} pairs, the largest move {worst} of its bound"
    );
    assert!(lip >= 50, "{lip} reads on the lip");
    assert!(pairs >= 1000, "{pairs} pairs");
}

/// Plan 0033 brief 7b bar 4: the sun term updates on a sun step. On Phase 6 bar 1's wall (the
/// levels generated from x -3072, -3072 and -3072 voxels west, inside each window) under the
/// key 30 degrees up from +x, the resident cells of the near map and every level on y = 0 read
/// visibility 1 with x in [-3000, 2000) and 0 with x in [2400, 3900) (the wall's shadow starts at
/// 2268). At 28 degrees no tile is written and the bytes hold. At 10 degrees every stamped tile
/// is written once, within `ceil(tiles / 128)` frames; then x in [-3000, -2000) reads 1 and [0,
/// 3900) reads 0 (the shadow from -1671), and a clip pixel on the ground there reads key 0. With
/// `look.far_sun_step` at `disc`, back at 30 degrees, the turn to 28 writes them too.
#[test]
fn the_sun_term_updates_on_a_sun_step() {
    use svet_render::settings::{FarSunStep, LookSettings};
    let world = wall_world_from([-24, -12, -6]);
    let place = Place {
        focus: VoxelCoord(EYE.map(|v| v as i32)),
        levels: 3,
        clip_window: 22,
        clip_records: 2048,
        budget: 256 << 20,
    };
    let Some(mut rig) = rig_at(&world, true, &place, WALL_SWITCH) else {
        return;
    };
    let stamped = set_sun_dir(&mut rig, sun_from_x(30.0));
    let camera = ground_camera();
    let b30 = term_bytes(&rig);
    let lit = term_row(&rig, &b30, -3000..2000, 63);
    let dark = term_row(&rig, &b30, 2400..3900, 0);
    println!("30 degrees: lit row {lit:?}, dark row {dark:?}");
    for (k, (all, at)) in lit.iter().chain(&dark).enumerate() {
        assert_eq!(
            all,
            at,
            "layer {}: cells off their value at 30 degrees",
            k % 4
        );
    }
    assert!(lit[1..].iter().all(|c| c.0 > 0) && dark[1..].iter().all(|c| c.0 > 0));
    assert!(lit[0].0 > 0, "no near cell on the lit row");
    turn_sun(&mut rig, sun_from_x(28.0));
    let (n28, _) = run_term_out(&mut rig, &camera);
    assert_eq!(n28, 0, "tiles written on a 2 degree turn at the key step");
    assert!(
        term_bytes(&rig) == b30,
        "the term's bytes after a 2 degree turn"
    );
    turn_sun(&mut rig, sun_from_x(10.0));
    let (n10, frames) = run_term_out(&mut rig, &camera);
    let books = svet_render::debug::sun_term_books(&rig.gpu);
    println!("10 degrees: {n10} tiles in {frames} frames, books {books:?}, {stamped} tiles");
    assert_eq!(n10, stamped, "every stamped tile written once");
    assert!(frames <= stamped.div_ceil(128), "{frames} frames");
    assert_eq!(books[0..2], [0, 0], "stale or uncomputed tiles left");
    let b10 = term_bytes(&rig);
    let lit = term_row(&rig, &b10, -3000..-2000, 63);
    let dark = term_row(&rig, &b10, 0..3900, 0);
    println!("10 degrees: lit row {lit:?}, dark row {dark:?}");
    for (k, (all, at)) in lit.iter().chain(&dark).enumerate() {
        assert_eq!(
            all,
            at,
            "layer {}: cells off their value at 10 degrees",
            k % 4
        );
    }
    assert!(lit[1..].iter().all(|c| c.0 > 0) && dark.iter().all(|c| c.0 > 0));
    let px = key_frame(&mut rig, &camera, 1);
    // The store's read is bilinear over the layer and the next coarser: a pixel within reach
    // of the generated ground's edge at |y| 1024 mixes the edge cell's lit side wall in, so
    // the shadowed ground is read two mip cells (128 voxels) inside it.
    const EDGE_IN: f32 = 1024.0 - 128.0;
    let clip: Vec<f32> = px
        .iter()
        .filter(|x| {
            x.found
                && x.level > 0
                && (0.0..3900.0).contains(&x.p[0])
                && x.p[1].abs() < EDGE_IN
                && x.p[2].abs() < 1e-3
        })
        .filter_map(|x| key_slot(x.slot))
        .collect();
    println!("10 degrees: clip ground pixels {}", clip.len());
    assert!(clip.len() > 100, "{} clip ground pixels", clip.len());
    assert!(
        clip.iter().all(|&v| v == 0.0),
        "a lit clip ground pixel at 10 degrees"
    );
    rig.frame.set_look(LookSettings {
        far_sun_step: FarSunStep::Disc,
        ..rig.frame.look()
    });
    turn_sun(&mut rig, sun_from_x(30.0));
    let (back, _) = run_term_out(&mut rig, &camera);
    turn_sun(&mut rig, sun_from_x(28.0));
    let (disc, _) = run_term_out(&mut rig, &camera);
    println!("disc: {back} tiles back at 30 degrees, {disc} on the turn to 28");
    assert_eq!(
        back, stamped,
        "every stamped tile written back at 30 degrees"
    );
    assert_eq!(
        disc, stamped,
        "every stamped tile written on the turn to 28 at disc"
    );
}

/// The first word (`sun_term.wgsl`'s `Store`: bit 0 computed, bits 1..7 the fraction) of the
/// store at world column `x` of `layer`, from `bytes` ([`term_bytes`]); `None` where the layer
/// does not hold it.
fn term_texel(rig: &FarRig, bytes: &[u8], layer: u8, x: [i32; 2]) -> Option<u32> {
    let [near, levels, _] = svet_render::debug::sun_store_textures(&rig.gpu);
    let t = svet_render::debug::sun_term_texel(&rig.gpu, layer, x)?;
    let (w, h) = if layer == 0 {
        (near.width(), near.height())
    } else {
        (levels.width(), levels.height())
    };
    let base = if layer == 0 {
        0
    } else {
        (near.width() * near.height() + (u32::from(layer) - 1) * w * h) as usize
    };
    let i = 16 * (base + (t[1] * w + t[0]) as usize);
    Some(u32::from_le_bytes([
        bytes[i],
        bytes[i + 1],
        bytes[i + 2],
        bytes[i + 3],
    ]))
}

/// The key visibility `sun_term.wgsl`'s filtered read gives a ground hit at `p` (z 0, face
/// normal +z, under its column's top of height 0, so each tap's lit depth passes it and the
/// up face rule does not apply) of clip level `level`, `dist` voxels along its ray, a lighting
/// pixel `px` voxels there per voxel of distance: bilinear over the four map cells around its
/// column in the finest layer whose map cell spans a lighting pixel, mixed toward the next
/// coarser over the octave. `None` where a tap's cell is not held or not computed.
fn blended_ground_key(rig: &FarRig, bytes: &[u8], p: [f32; 3], level: u8, px: f32) -> Option<f32> {
    let layer_vis = |layer: u8| -> Option<f32> {
        let e = (2i32 << layer) as f32;
        let q = [p[0] / e - 0.5, p[1] / e - 0.5];
        let b = q.map(|v| v.floor());
        let f = [q[0] - b[0], q[1] - b[1]];
        let mut v = 0.0;
        for i in 0..4 {
            let o = [i & 1, i >> 1];
            let w = (if o[0] == 1 { f[0] } else { 1.0 - f[0] })
                * (if o[1] == 1 { f[1] } else { 1.0 - f[1] });
            let c = [0, 1].map(|a| (b[a] as i32 + o[a]) * (2 << layer));
            let t = term_texel(rig, bytes, layer, c).filter(|&t| t != 0)?;
            v += w * ((t >> 1) & 0x3F) as f32 / 63.0;
        }
        Some(v)
    };
    let u = (px / 2.0).log2();
    let l = (u.ceil().max(f32::from(level)) as u8).min(3);
    let w = if l >= 3 {
        0.0
    } else {
        (u - f32::from(l) + 1.0).clamp(0.0, 1.0)
    };
    let a = layer_vis(l)?;
    if w == 0.0 {
        return Some(a);
    }
    Some(a + (layer_vis(l + 1)? - a) * w)
}

/// Plan 0033 brief 7c bar 3: the term read is the blend of its cells. On bar 4's wall (the
/// levels from x -3072) under the key 30 degrees up from +x and the sun's own radius (0.2665
/// degrees; the shadow's line at x 2268, its penumbra 38 voxels), the camera still at (0.5,
/// 0.5, 1500.5) looking at the line with a 0.4 rad field of view under FSR 2 (the hit pass
/// jitters, the lighting at the internal size): in each of 16 frames every clip pixel of the
/// ground with hit x in [1900, 2700) and |y| under 400 holds the lit value the CPU blends from
/// the store's fractions read back ([`blended_ground_key`]) times the sun's height (the up
/// mean's cosine) within 2/255, and at least 100 of them read a visibility (the lit value over
/// that cosine) strictly between 0.1 and 0.9. Brief 7e re-points it at the store.
#[test]
fn the_term_read_is_the_blend_of_its_cells() {
    use svet_render::settings::{Fsr2Settings, UpscalerKind};
    let world = wall_world_from([-24, -12, -6]);
    let place = Place {
        focus: VoxelCoord(EYE.map(|v| v as i32)),
        levels: 3,
        clip_window: 22,
        clip_records: 2048,
        budget: 256 << 20,
    };
    let Some(mut rig) = rig_at(&world, true, &place, WALL_SWITCH) else {
        return;
    };
    let _ = set_sun_dir(&mut rig, sun_from_x(30.0));
    rig.frame
        .set_upscaler_kind(UpscalerKind::Fsr2(Fsr2Settings::default()));
    let eye = [0.5, 0.5, 1500.5];
    let vfov = 0.4f32;
    let camera = svet_render::Camera {
        pitch: -(1500.5f32 / 2267.5).atan(),
        vfov,
        ..camera_looking_x(eye)
    };
    let bytes = term_bytes(&rig);
    let size = rig.frame.internal_size();
    // A lighting pixel's edge per voxel of distance: the view's width over its pixels.
    let per_t = 2.0 * (vfov * 0.5).tan() * size[0] as f32 / size[1] as f32 / size[0] as f32;
    let (mut picked, mut off, mut worst, mut between_min) = (0usize, 0usize, 0f32, usize::MAX);
    for f in 0..16 {
        let px = key_frame(&mut rig, &camera, 1);
        let mut between = 0;
        for x in &px {
            let on = x.found
                && x.level > 0
                && (1900.0..2700.0).contains(&x.p[0])
                && x.p[1].abs() < 400.0
                && x.p[2].abs() < 1e-3
                && near(x.n, [0.0, 0.0, 1.0]);
            if !on {
                continue;
            }
            picked += 1;
            let want = blended_ground_key(
                &rig,
                &bytes,
                [x.p[0], x.p[1], x.p[2]],
                x.level as u8,
                x.p[3] * per_t,
            )
            .expect("every tap's cell computed");
            // The slot holds the store's lit value: the visibility times the up normal's
            // cosine on the sun (the flat ground's up mean is (0, 0, 1) exactly).
            let lz = sun_from_x(30.0)[2];
            let got = key_slot(x.slot).expect("a key slot");
            let d = (got - want * lz).abs();
            worst = worst.max(d);
            off += usize::from(d > 2.0 / 255.0);
            between += usize::from(got / lz > 0.1 && got / lz < 0.9);
        }
        between_min = between_min.min(between);
        println!("frame {f}: strictly between 0.1 and 0.9: {between}");
    }
    println!(
        "blend: internal {size:?}, {picked} ground pixel-frames, {off} off the blend by more than 2/255, worst {worst:.4}; at least {between_min} between 0.1 and 0.9 a frame"
    );
    assert!(picked > 16 * 500, "{picked} ground pixel-frames");
    assert_eq!(off, 0, "pixel-frames off the CPU's blend (worst {worst})");
    assert!(
        between_min >= 100,
        "{between_min} pixels between 0.1 and 0.9 in a frame"
    );
}

/// The step of brief 7e's store tests: a box of 8 voxels on the plane at x [128, 192), y [-32,
/// 32), aligned to level 3's map cell (16 voxels), so a level's cell is solid exactly where its
/// voxels are: a step of 8 near voxels, 4, 2 and 1 cells at levels 1, 2 and 3.
const STEP: ([i32; 3], [i32; 3]) = ([128, -32, 0], [192, 32, 8]);

/// [`wall_world_from`]'s extents with [`STEP`] in place of the wall.
fn step_world() -> World {
    let source = PlaneBoxSource::new(GROUND).with_box(STEP.0, STEP.1, GROUND);
    let world = World::generate(ChunkExtent::new(NEAR.0, NEAR.1), &source, &cave_table());
    for (k, lo, hi) in [
        (1, [-24, -8, -1], [23, 8, 8]),
        (2, [-12, -4, -1], [23, 4, 4]),
        (3, [-6, -2, -1], [21, 2, 2]),
    ] {
        world.generate_clip(k, ChunkExtent::new(lo, hi), MipRule::Half, &source, 4);
    }
    world
}

/// Whether layer `layer`'s cell `q` (cells of `2^layer` voxels) is solid in [`step_world`].
fn step_solid(layer: u8, q: [i32; 3]) -> bool {
    let s = |v: i32| v >> layer;
    q[2] < 0 || (0..3).all(|a| s(STEP.0[a]) <= q[a] && q[a] < s(STEP.1[a]))
}

/// The height (top voxel + 1) of map cell `c` of `layer` in [`step_world`].
fn step_top(layer: u8, c: [i32; 2]) -> i32 {
    let mut h = 0;
    for i in 0..4 {
        let col = [2 * c[0] + (i & 1), 2 * c[1] + (i >> 1)];
        if step_solid(layer, [col[0], col[1], 0]) {
            h = h.max((8 >> layer) << layer);
        }
    }
    h
}

/// `far_sun.wgsl`'s `layer_gradient` on the CPU.
fn step_gradient(layer: u8, q: [i32; 3], fallback: [f32; 3]) -> [f32; 3] {
    let mut g = [0f32; 3];
    for z in -1..=1 {
        for y in -1..=1 {
            for x in -1..=1 {
                if (x, y, z) != (0, 0, 0) && step_solid(layer, [q[0] + x, q[1] + y, q[2] + z]) {
                    g[0] += x as f32;
                    g[1] += y as f32;
                    g[2] += z as f32;
                }
            }
        }
    }
    let l = (g[0] * g[0] + g[1] * g[1] + g[2] * g[2]).sqrt();
    if l < 1e-6 {
        fallback
    } else {
        g.map(|v| -v / l)
    }
}

/// One map cell's store geometry: the up mean, the four walls' means and areas (+x, -x, +y, -y).
#[derive(Debug, Clone, Copy, PartialEq)]
struct StoreGeo {
    up: [f32; 3],
    walls: [[f32; 3]; 4],
    area: [f32; 4],
}

const SIDES: [[i32; 2]; 4] = [[1, 0], [-1, 0], [0, 1], [0, -1]];

/// `far_sun.wgsl`'s `store_geometry` on the CPU, over [`step_world`].
fn step_geometry(layer: u8, c: [i32; 2]) -> StoreGeo {
    let own = step_top(layer, c);
    let zt = (own - 1) >> layer;
    let (mut up, mut n_up) = ([0f32; 3], 0.0);
    for i in 0..4 {
        let col = [2 * c[0] + (i & 1), 2 * c[1] + (i >> 1)];
        for dz in 0..4 {
            let q = [col[0], col[1], zt - dz];
            if step_solid(layer, q) {
                if !step_solid(layer, [q[0], q[1], q[2] + 1]) {
                    let n = step_gradient(layer, q, [0.0, 0.0, 1.0]);
                    (0..3).for_each(|a| up[a] += n[a]);
                    n_up += 1.0;
                }
                break;
            }
        }
    }
    let up = if n_up > 0.0 {
        up.map(|v| v / n_up)
    } else {
        [0.0, 0.0, 1.0]
    };
    let mut g = StoreGeo {
        up,
        walls: [[0.0; 3]; 4],
        area: [0.0; 4],
    };
    for (k, side) in SIDES.iter().enumerate() {
        let hn = step_top(layer, [c[0] + side[0], c[1] + side[1]]);
        let h = (own - hn) >> layer;
        if h <= 0 {
            continue;
        }
        let n = h.min(8);
        let first = [2 * c[0] + side[0].max(0), 2 * c[1] + side[1].max(0)];
        let along = [side[1].abs(), side[0].abs()];
        let face = [side[0] as f32, side[1] as f32, 0.0];
        let (mut sum, mut cnt) = ([0f32; 3], 0.0);
        for j in 0..n {
            let q = [
                first[0] + along[0] * (j & 1),
                first[1] + along[1] * (j & 1),
                zt - (j * h) / n,
            ];
            if step_solid(layer, q) && !step_solid(layer, [q[0] + side[0], q[1] + side[1], q[2]]) {
                let v = step_gradient(layer, q, face);
                (0..3).for_each(|a| sum[a] += v[a]);
                cnt += 1.0;
            }
        }
        g.area[k] = h as f32;
        g.walls[k] = if cnt > 0.0 {
            sum.map(|v| v / cnt)
        } else {
            face
        };
    }
    g
}

/// `sun_term.wgsl`'s `bits_get` on a store texel.
fn store_bits(t: [u32; 4], off: u32, n: u32) -> u32 {
    let (w, s) = ((off / 32) as usize, off % 32);
    let mut v = t[w] >> s;
    if s + n > 32 {
        v |= t[w + 1] << (32 - s);
    }
    v & ((1 << n) - 1)
}

/// A store texel unpacked: computed, the fraction, the line, and its geometry.
fn store_unpack(t: [u32; 4]) -> (bool, f32, u32, StoreGeo) {
    let vec = |off: u32, n: u32, m: f32| {
        [0, 1, 2].map(|a| (store_bits(t, off + a * n, n) as f32 - m) / m)
    };
    let g = StoreGeo {
        up: vec(33, 7, 63.0),
        walls: [0, 1, 2, 3].map(|i| vec(54 + 18 * i, 6, 31.0)),
        area: [0, 1, 2, 3].map(|i| store_bits(t, 17 + 4 * i, 4) as f32),
    };
    (
        t[0] & 1 == 1,
        store_bits(t, 1, 6) as f32 / 63.0,
        store_bits(t, 7, 10),
        g,
    )
}

/// The store's texels read back: the near map's, the levels' (three layers) and the two mips
/// over level 3.
fn store_texels(rig: &FarRig) -> [Vec<[u32; 4]>; 4] {
    let [near, levels, mips] = svet_render::debug::sun_store_textures(&rig.gpu);
    let r = |t, m| svet_render::debug::read_rgba32u_mip(&rig.device, &rig.queue, t, m);
    [r(near, 0), r(levels, 0), r(mips, 0), r(mips, 1)]
}

/// The store's texel of world column `x` in `layer` (0 near, `k` level `k`), from `texels`
/// ([`store_texels`]); `None` where the layer does not hold it.
fn store_at(rig: &FarRig, texels: &[Vec<[u32; 4]>; 4], layer: u8, x: [i32; 2]) -> Option<[u32; 4]> {
    let [near, levels, _] = svet_render::debug::sun_store_textures(&rig.gpu);
    let t = svet_render::debug::sun_term_texel(&rig.gpu, layer, x)?;
    Some(if layer == 0 {
        texels[0][(t[1] * near.width() + t[0]) as usize]
    } else {
        let (w, h) = (levels.width(), levels.height());
        texels[1][((u32::from(layer) - 1) * w * h + t[1] * w + t[0]) as usize]
    })
}

/// The map cells of `layer` over [`STEP`] and two cells around it.
fn step_cells(layer: u8) -> Vec<[i32; 2]> {
    let e = 2 << layer;
    let span = |a: usize| (STEP.0[a] / e - 2)..(STEP.1[a] / e + 2);
    span(1).flat_map(|y| span(0).map(move |x| [x, y])).collect()
}

/// The rig of [`step_world`] at [`wall_rig`]'s placement under the key `el` degrees up from +x.
fn step_rig(el: f32) -> Option<FarRig> {
    let place = Place {
        focus: VoxelCoord(EYE.map(|v| v as i32)),
        levels: 3,
        clip_window: 22,
        clip_records: 2048,
        budget: 256 << 20,
    };
    let mut rig = rig_at(&step_world(), true, &place, WALL_SWITCH)?;
    set_sun(&mut rig, el);
    Some(rig)
}

/// Plan 0033 brief 7e bar 3, the store's geometry. On [`STEP`] under the key 30 degrees up
/// from +x, every map cell of the near map and each level over the step and two cells around
/// it is computed and holds the geometry `far_sun.wgsl` bakes, summed on the CPU
/// ([`step_geometry`]): the areas exactly (a flat ground cell none, a cell over the step `8 /
/// 2^k` on its side) and each mean within one quantisation step an axis (1/63 up, 1/31 a
/// wall). A flat ground cell holds the up normal (0, 0, 1) at full length exactly.
#[test]
fn the_store_holds_its_cells_geometry() {
    let Some(rig) = step_rig(30.0) else {
        return;
    };
    let texels = store_texels(&rig);
    let (mut cells, mut walled, mut flat) = (0, [0; 4], 0);
    for layer in 0..=3u8 {
        let e = 2 << layer;
        for c in step_cells(layer) {
            let t = store_at(&rig, &texels, layer, [c[0] * e, c[1] * e])
                .unwrap_or_else(|| panic!("layer {layer} cell {c:?} not held"));
            let (found, _, _, got) = store_unpack(t);
            assert!(found, "layer {layer} cell {c:?} not computed");
            let want = step_geometry(layer, c);
            assert_eq!(got.area, want.area, "layer {layer} cell {c:?} areas");
            let within =
                |a: [f32; 3], b: [f32; 3], q: f32| (0..3).all(|i| (a[i] - b[i]).abs() <= q + 1e-4);
            assert!(
                within(got.up, want.up, 1.0 / 63.0),
                "layer {layer} cell {c:?} up {:?} against {:?}",
                got.up,
                want.up
            );
            for k in 0..4 {
                assert!(
                    within(got.walls[k], want.walls[k], 1.0 / 31.0),
                    "layer {layer} cell {c:?} wall {k} {:?} against {:?}",
                    got.walls[k],
                    want.walls[k]
                );
            }
            if want.area == [0.0; 4] && want.up == [0.0, 0.0, 1.0] {
                assert_eq!(
                    got.up,
                    [0.0, 0.0, 1.0],
                    "layer {layer} cell {c:?}: a flat cell's up"
                );
                flat += 1;
            }
            if want.area[1] > 0.0 {
                assert_eq!(want.area[1], (8 >> layer) as f32);
                walled[usize::from(layer)] += 1;
            }
            cells += 1;
        }
    }
    println!(
        "store geometry: {cells} cells, {flat} flat, cells over the step's -x side by layer {walled:?}"
    );
    assert!(
        walled.iter().all(|&n| n >= 2) && flat > 100,
        "the scene's cells"
    );
}

/// Plan 0033 brief 7e bar 3, the mips and the turn. On [`STEP`] under the key 30 degrees up from
/// +x: each texel of the two mips over level 3 over the step is the mean of its four (sixteen)
/// level-3 texels, each wall mean premultiplied by its wall's share above the line, within one
/// quantisation step (areas rounded half to even, as WGSL rounds). A turn to 28 degrees (inside the 3 degree step) writes 0
/// tiles and leaves the store's bytes equal; a turn to 10 writes every tile again and leaves
/// every geometry bit (17 to 126) of the near map's and the levels' texels equal, while the
/// fraction or the line moves on some cell.
#[test]
fn the_store_mips_are_means_and_a_turn_keeps_its_geometry() {
    let Some(mut rig) = step_rig(30.0) else {
        return;
    };
    let texels = store_texels(&rig);
    let [_, levels, mips] = svet_render::debug::sun_store_textures(&rig.gpu);
    let (lw, lh) = (levels.width(), levels.height());
    let mut checked = 0;
    for c in step_cells(3) {
        let Some(t) = svet_render::debug::sun_term_texel(&rig.gpu, 3, [c[0] * 16, c[1] * 16])
        else {
            continue;
        };
        for (m, n) in [(1u32, 2i32), (2, 4)] {
            if t[0] % (n as u32) != 0 || t[1] % (n as u32) != 0 || c[0] % n != 0 || c[1] % n != 0 {
                continue;
            }
            let mut want = (0f32, [0f32; 3], [[0f32; 3]; 4], [0f32; 4]);
            for dy in 0..n {
                for dx in 0..n {
                    let at = (2 * lw * lh + (t[1] + dy as u32) * lw + t[0] + dx as u32) as usize;
                    let (_, frac, line, g) = store_unpack(texels[1][at]);
                    want.0 += frac;
                    (0..3).for_each(|a| want.1[a] += g.up[a]);
                    for k in 0..4 {
                        let share = if line >= 1023 || g.area[k] <= 0.0 {
                            1.0
                        } else {
                            ((line as f32 + 0.5) * 8.0 / (g.area[k] * 8.0)).clamp(0.0, 1.0)
                        };
                        (0..3).for_each(|a| want.2[k][a] += g.walls[k][a] * share);
                        want.3[k] += g.area[k];
                    }
                }
            }
            let inv = 1.0 / (n * n) as f32;
            let mw = mips.width() >> (m - 1);
            let got = texels[1 + m as usize][((t[1] / n as u32) * mw + t[0] / n as u32) as usize];
            let (found, frac, line, g) = store_unpack(got);
            assert!(found && line == 1023, "mip {m} over {c:?}");
            assert!(
                (frac - want.0 * inv).abs() <= 1.0 / 63.0 + 1e-4,
                "mip {m} over {c:?} frac"
            );
            for a in 0..3 {
                assert!(
                    (g.up[a] - want.1[a] * inv).abs() <= 1.0 / 63.0 + 1e-4,
                    "mip {m} over {c:?} up"
                );
                for k in 0..4 {
                    assert!(
                        (g.walls[k][a] - want.2[k][a] * inv).abs() <= 1.0 / 31.0 + 1e-4,
                        "mip {m} over {c:?} wall {k}: {:?} against {:?}",
                        g.walls[k],
                        want.2[k].map(|v| v * inv)
                    );
                }
            }
            for k in 0..4 {
                assert_eq!(
                    g.area[k],
                    (want.3[k] * inv).round_ties_even(),
                    "mip {m} over {c:?} area {k}"
                );
            }
            checked += 1;
        }
    }
    println!("store mips: {checked} texels checked");
    assert!(checked >= 4, "{checked} mip texels over the step");
    let camera = ground_camera();
    turn_sun(&mut rig, sun_from_x(28.0));
    let (n28, _) = run_term_out(&mut rig, &camera);
    assert_eq!(n28, 0, "tiles written on a 2 degree turn");
    assert!(
        store_texels(&rig) == texels,
        "the store's bytes after a 2 degree turn"
    );
    turn_sun(&mut rig, sun_from_x(10.0));
    let (n10, _) = run_term_out(&mut rig, &camera);
    let after = store_texels(&rig);
    let geo = |t: [u32; 4]| [t[0] >> 17, t[1], t[2], t[3]];
    let (mut moved, mut total) = (0usize, 0usize);
    for k in 0..2 {
        for (a, b) in texels[k].iter().zip(&after[k]) {
            if a[0] & 1 == 1 {
                assert_eq!(geo(*a), geo(*b), "a geometry bit moved on the turn");
                total += 1;
                moved += usize::from(store_bits(*a, 1, 16) != store_bits(*b, 1, 16));
            }
        }
    }
    println!(
        "turn to 10 degrees: {n10} tiles, {moved} of {total} computed texels moved their fraction or line"
    );
    assert!(n10 > 0 && moved > 0, "the turn rewrote nothing");
}

/// Readings, run by hand (`--run-ignored only -E 'test(=reading::<name>)'`).
mod reading {
    use super::*;

    #[allow(
        clippy::disallowed_methods,
        reason = "a reading of the sun term pass's wall time; nothing asserts on it"
    )]
    fn clock() -> std::time::Instant {
        std::time::Instant::now()
    }

    #[allow(
        clippy::disallowed_methods,
        reason = "a reading of the sun term pass's wall time; nothing asserts on it"
    )]
    fn ms_since(t: std::time::Instant) -> f64 {
        t.elapsed().as_secs_f64() * 1e3
    }

    /// Brief 7e bar 3's reading: the sun term pass's wall time a tile (drain submitted and
    /// waited on, `SVET_TEST_ADAPTER`'s device) on [`wall_world_from`]`([-24, -12, -6])`: every
    /// tile fresh under the key 30 degrees up from +x (the store's geometry baked), then a turn
    /// to 10 degrees and back to 30 (the turn alone: the geometry kept), each drain three times
    /// from a fresh rig's books where it repeats (the turn pair alternates).
    #[test]
    #[ignore = "reading"]
    fn sun_pass_time_a_tile() {
        let world = wall_world_from([-24, -12, -6]);
        let place = Place {
            focus: VoxelCoord(EYE.map(|v| v as i32)),
            levels: 3,
            clip_window: 22,
            clip_records: 2048,
            budget: 256 << 20,
        };
        for run in 0..3 {
            let Some((device, queue, name)) = reading_device(place.budget) else {
                return;
            };
            let mut rig = rig_with(device, queue, &world, true, &place, WALL_SWITCH);
            rig.frame.set_lighting(svet_render::settings::Lighting {
                lamp: false,
                ..svet_render::settings::Lighting::default()
            });
            let drain = |rig: &mut FarRig, el: f32| {
                turn_sun(rig, sun_from_x(el));
                let _ = rig.device.poll(wgpu::PollType::wait_indefinitely());
                let t = clock();
                let n = rig.frame.drain_sun_terms(&rig.gpu, EYE).tiles;
                let _ = rig.device.poll(wgpu::PollType::wait_indefinitely());
                let ms = ms_since(t);
                (n, ms)
            };
            for (arm, el) in [("fresh", 30.0), ("turn", 10.0), ("turn", 30.0)] {
                let (n, ms) = drain(&mut rig, el);
                println!(
                    "sun pass {name} run {run} {arm} to {el}: {n} tiles in {ms:.1} ms, {:.2} us a tile",
                    ms * 1e3 / f64::from(n.max(1))
                );
            }
        }
    }
}
