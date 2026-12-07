//! The far field's skeleton (ADR-0028, ADR-0095) on the software adapter, rasterised: a
//! box 150 m away on a ground plane is absent with the far field off and hit at exactly its
//! face with it on, the ground splits by distance into the near level and level 1, and a clip
//! hit reads no baked store and draws no emissive sample. Under the far light history a far face
//! at rest keeps the picture of its first frames, and a far record past level 1's start keeps no
//! light from a pass that brought it inside as a store face.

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
/// standing out of it; its coarse path the near chunks' mips (`MipRule::Half` on level 1).
struct Slope;

impl Slope {
    fn solid(v: [i32; 3]) -> bool {
        let in_box = (600..650).contains(&v[0]) && (-40..40).contains(&v[1]) && v[2] < 250;
        4 * v[2] < v[0] || in_box
    }

    /// The one material of the full chunk at `lo` when it has one.
    fn plain(lo: [i32; 3]) -> Option<MaterialId> {
        let hi = lo.map(|v| v + 63);
        let meets_box = lo[0] < 650 && hi[0] >= 600 && lo[1] < 40 && hi[1] >= -40 && lo[2] < 250;
        if 4 * hi[2] < lo[0] {
            Some(GROUND)
        } else if 4 * lo[2] >= hi[0] && !meets_box {
            Some(svet_world::AIR)
        } else {
            None
        }
    }
}

impl svet_world::WorldSource for Slope {
    fn chunk(&self, coord: svet_world::ChunkCoord, out: &mut svet_world::layout::Chunk) {
        svet_world::FnSource(|v| {
            if Slope::solid(v) {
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
            match Slope::plain(full.min_voxel().0) {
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
    let world = World::generate(ChunkExtent::new(NEAR.0, NEAR.1), &Slope, &cave_table());
    world.generate_clip(
        1,
        ChunkExtent::new(SLOPE_LEVEL1.0, SLOPE_LEVEL1.1),
        MipRule::Half,
        &Slope,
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
/// `far_rest`), which reads no pixel with the history off.
const STAIR_OFF_HASH: [u64; 2] = [0xeb22_8e14_b962_ba18, 0xf092_8dba_bb99_7234];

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

/// [`Slope`] over the near chunks x -1..4, y -2..2, z -1..2 (to 256 voxels along x) and level
/// 1's clip chunks over x -1..4, y -1..1, z -1..2 (to 512): [`far_pass`]'s path and the views
/// along it, generated in a third of [`slope_world`]'s time.
fn pass_world() -> World {
    let world = World::generate(
        ChunkExtent::new([-1, -2, -1], [4, 2, 2]),
        &Slope,
        &cave_table(),
    );
    world.generate_clip(
        1,
        ChunkExtent::new([-1, -1, -1], [4, 1, 2]),
        MipRule::Half,
        &Slope,
        4,
    );
    world
}

/// One lighting pixel of a frame of [`far_pass`]: its hit's position and `t` (`3e38` on a
/// miss), its level (the full pixel's whose hit it took), its accumulated rgb and its age.
struct LitPx {
    p: [f32; 4],
    level: u16,
    acc: [f32; 3],
    age: f32,
}

/// The lighting grid of `frame`'s last frame at `size` (full) over `light` (the grid): each
/// lighting pixel's level is that of the full pixel of its block whose hit it took
/// (`composite.wgsl`'s `downsample`), found by its position.
fn lit_pixels(rig: &FarRig, frame: &Frame, size: [u32; 2], light: [u32; 2]) -> Vec<LitPx> {
    use svet_render::debug::{read_float, read_rgba16u, read_rgba32f};
    let (d, q) = (&rig.device, &rig.queue);
    let full = read_rgba32f(d, q, svet_render::debug::hit_positions(frame));
    let info = read_rgba16u(d, q, svet_render::debug::hit_records(frame));
    let pos = read_rgba32f(d, q, svet_render::debug::light_hit_positions(frame));
    let acc = read_float(d, q, svet_render::debug::accumulated(frame));
    let mom = read_float(d, q, svet_render::debug::moments(frame));
    let (sx, sy) = (size[0] / light[0], size[1] / light[1]);
    (0..light[0] * light[1])
        .map(|i| {
            let (lx, ly) = (i % light[0], i / light[0]);
            let p = pos[i as usize];
            let level = (0..sx * sy)
                .map(|k| ((ly * sy + k / sx) * size[0] + lx * sx + k % sx) as usize)
                .find(|&f| full[f] == p)
                .map(|f| (info[f][3] >> 7) & 3)
                .unwrap_or_else(|| {
                    panic!("lighting pixel {lx},{ly}'s hit {p:?} is no full pixel's")
                });
            let a = acc[i as usize];
            LitPx {
                p,
                level,
                acc: [a[0], a[1], a[2]],
                age: mom[i as usize][2],
            }
        })
        .collect()
}

/// The marked patch of [`Slope`]: its surface (within a level-1 cell and a voxel) over x
/// 180..230, y -16..16, in shade under [`far_pass`]'s sun (10 degrees up from +x, under the
/// slope's 14).
fn on_patch(p: [f32; 4]) -> bool {
    p[3] < 1.0e30
        && (180.0..230.0).contains(&p[0])
        && p[1].abs() <= 16.0
        && (p[2] - p[0] / 4.0).abs() <= 3.0
}

/// Whether a lighting pixel's hit is a far record past `s`: level 1 or more at `t >= s`.
fn past_s(x: &LitPx) -> bool {
    x.p[3] < 1.0e30 && x.level >= 1 && x.p[3] >= SWITCH_1
}

/// What [`far_pass`] read.
struct PassReading {
    /// Over the rest inside `s`: the fewest patch pixels a frame, the patch pixels that read
    /// no store ([`past_s`]) and those whose accumulated rgb is 0.
    inside: (usize, usize, usize),
    /// The first frame of the flight back whose every patch pixel is [`past_s`]: its index,
    /// its patch pixels and those whose age is over 1.
    back: Option<(usize, usize, usize)>,
    /// Over every frame, the [`past_s`] pixels whose accumulated rgb is not 0; those of them
    /// aged `FALLBACK_CAP` or more; the first frame with one.
    kept: (usize, usize, Option<usize>),
    /// The last frame's patch mean linear luminance over the full pixels.
    lum: f64,
}

/// Brief 11h's pass over [`pass_world`] at `size`: High's lighting (lamp off, exposure 4
/// manual) and far normal, a sun 10 degrees up from +x, the store baked around the patch
/// ([`on_patch`]), level 1 from `s` = 96 with no band and the ramp `ramp`, `hooks` set. The
/// camera rides 40 voxels over the slope looking +x, pitched 0.2 down. With `pass`, it rests 16
/// frames at A (0.5, 0.5, 40.5), where the patch lies past `s + 64`; flies 70 frames of 2
/// voxels along x and 0.5 up to (140.5, 0.5, 75.5), where the patch lies inside `s` at far
/// weight 1; rests `FALLBACK_CAP` + 8 frames; flies back to A in 70 and rests 16. Without, it
/// rests at A for as many frames. The steps are short so that a pixel's history is mostly
/// taken under the motion (at 7 a frame most of the patch's are dropped where it crosses `s`).
fn far_pass(
    size: [u32; 2],
    ramp: f32,
    hooks: svet_render::settings::LightHooks,
    pass: bool,
) -> Option<PassReading> {
    use svet_render::settings::LookSettings;
    use svet_render::sky::{Body, SUN_ANGULAR_RADIUS, Sky};
    let world = pass_world();
    let mut rig = far_rig(&world, true, 1)?;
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
    let body = |el: f32, az: f32, illuminance| {
        let (e, a) = (el.to_radians(), az.to_radians());
        Body {
            direction: [e.cos() * a.sin(), e.cos() * a.cos(), e.sin()],
            illuminance,
            angular_radius: SUN_ANGULAR_RADIUS,
        }
    };
    frame.set_sky(Some(Sky {
        altitude_zero_z: 0.0,
        ..Sky::new(body(10.0, 90.0, [1.0; 3]), body(-10.0, 270.0, [0.0; 3]))
    }));
    frame.light_mut().set_light_hooks(hooks);
    bake_around(&mut rig.gpu, &mut frame, &world, [205, 0, 51], 1, 64);
    let a = [0.5, 0.5, 40.5];
    let at = |k: u32| [a[0] + 2.0 * k as f32, a[1], a[2] + 0.5 * k as f32];
    // The phases: 0 the rest at A, 1 the flight in, 2 the rest inside, 3 the flight back, 4
    // the rest at A.
    let mut path: Vec<([f32; 3], u8)> = vec![(a, 0); 16];
    path.extend((1..=70).map(|k| (at(k), 1)));
    path.extend(std::iter::repeat_n((at(70), 2), FALLBACK_CAP as usize + 8));
    path.extend((0..70).rev().map(|k| (at(k), 3)));
    path.extend(std::iter::repeat_n((a, 4), 16));
    let grid = svet_render::debug::accumulated(&frame).size();
    let light = [grid.width, grid.height];
    let mut r = PassReading {
        inside: (usize::MAX, 0, 0),
        back: None,
        kept: (0, 0, None),
        lum: 0.0,
    };
    for (i, &(eye, phase)) in path.iter().enumerate() {
        let camera = svet_render::Camera {
            pitch: -0.2,
            ..camera_looking_x(if pass { eye } else { a })
        };
        frame.render_once(&rig.gpu, &camera, &LightSettings::default());
        let px = lit_pixels(&rig, &frame, size, light);
        for x in px.iter().filter(|x| past_s(x) && x.acc != [0.0; 3]) {
            r.kept.0 += 1;
            r.kept.1 += usize::from(x.age >= FALLBACK_CAP);
            r.kept.2.get_or_insert(i);
        }
        let patch: Vec<&LitPx> = px.iter().filter(|x| on_patch(x.p)).collect();
        if pass && phase == 2 {
            r.inside.0 = r.inside.0.min(patch.len());
            r.inside.1 += patch.iter().filter(|x| past_s(x)).count();
            r.inside.2 += patch.iter().filter(|x| x.acc == [0.0; 3]).count();
        }
        let past = !patch.is_empty() && patch.iter().all(|x| past_s(x));
        if pass && phase == 3 && r.back.is_none() && past {
            let aged = patch.iter().filter(|x| x.age > 1.0).count();
            r.back = Some((i, patch.len(), aged));
        }
    }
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
        "{size:?} ramp {ramp} pass {pass} key_off {}: inside s (fewest patch px, reading no store, accumulated 0) {:?}; first frame back with the patch past s (frame, patch px, aged over 1) {:?}; past-s pixels keeping light over all frames (pixel-frames, aged >= {FALLBACK_CAP}, first frame) {:?}; last frame's patch luminance {:.6}",
        hooks.key_off, r.inside, r.back, r.kept, r.lum
    );
    Some(r)
}

/// Asserts brief 11h's bars 8 and 9 on [`far_pass`] at `size` with the ramp `ramp`: inside `s`
/// every patch pixel reads the store with accumulated rgb over 0 (at least `min_patch` of them
/// a frame); on the first frame back with the patch past `s`, at least half its pixels took a
/// history; on every frame every hit at level 1 or more at `t >= s` has accumulated rgb 0.
fn assert_far_pass(size: [u32; 2], ramp: f32, min_patch: usize) -> Option<PassReading> {
    let r = far_pass(size, ramp, Default::default(), true)?;
    assert!(
        r.inside.0 >= min_patch,
        "{} patch pixels inside s",
        r.inside.0
    );
    assert_eq!(r.inside.1, 0, "patch pixels inside s that read no store");
    assert_eq!(r.inside.2, 0, "patch pixels inside s with accumulated 0");
    let (_, n, aged) = r.back.expect("the patch lies past s on the way back");
    assert!(2 * aged >= n, "{aged} of {n} patch pixels took a history");
    assert_eq!(
        r.kept.0, 0,
        "far pixels past s keeping light ({} aged >= FALLBACK_CAP, first at frame {:?})",
        r.kept.1, r.kept.2
    );
    Some(r)
}

/// Plan 0033 brief 11h (bars 8 and 9), the gated size (160 x 90) and the 64-voxel ramp: a far
/// record keeps no light from its time in the store. After a pass from A in to a rest with the
/// shaded patch inside `s` (store pixels, accumulated over 0) and back to A, no pixel hit at
/// level 1 or more at `t >= s`, in the ramp or past it, holds accumulated light on any frame,
/// though at least half the patch's pixels past `s` took the store pixels' histories.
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
            let pass = far_pass([WIDTH, HEIGHT], ramp, hooks, true).expect("a device");
            let rest = far_pass([WIDTH, HEIGHT], ramp, hooks, false).expect("a device");
            println!(
                "bar 10: ramp {ramp} key_off {key_off}: the patch's luminance after the pass over the rest's {:.4}",
                pass.lum / rest.lum
            );
        }
    }
}
