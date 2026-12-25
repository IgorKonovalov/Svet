//! The far field's skeleton (ADR-0028, ADR-0095) on the software adapter, rasterised: a
//! box 150 m away on a ground plane is absent with the far field off and hit at exactly its
//! face with it on, the ground splits by distance into the near level and level 1, and a clip
//! hit reads no baked store and draws no emissive sample. Under the far light history a far face
//! at rest keeps the picture of its first frames, and a far record past level 1's start keeps no
//! light from a pass that brought it inside as a store face; over the ramp past it the store's
//! light is the accumulated part, and no sun leaks into cast shadow where the seam passes. A far
//! rest under the upscaler's jitter is still along a cast shadow's edge. At full resolution a
//! pixel with no traced sample passes around the spatial filter and is no tap of it.

#[path = "gpu_far_field/clip.rs"]
mod clip;
#[path = "gpu_far_field/filter.rs"]
mod filter;
#[path = "gpu_far_field/golden.rs"]
mod golden;
#[path = "gpu_far_field/sky.rs"]
mod sky;
#[path = "gpu_far_field/start.rs"]
mod start;
#[path = "gpu_far_field/sun.rs"]
mod sun;
#[path = "gpu_far_field/sun_3d.rs"]
mod sun_3d;
use flythrough::test_support as support;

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
        clip_quads: 4 << 20,
        ..GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()))
    };
    let mut gpu = GpuWorld::with_config(&device, &queue, cfg);
    gpu.set_focus(place.focus);
    gpu.set_far(place.levels, switch);
    while svet_render::test_support::sync_now(&mut gpu, world)
        .expect("the mirror fits")
        .pending_chunks
        > 0
        || svet_render::debug::far_stats(&gpu).is_some_and(|s| s.pending > 0)
    {}
    println!("far field: {:?}", svet_render::debug::far_stats(&gpu));
    let mut frame = Frame::new(&device, &queue, WIDTH, HEIGHT);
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
/// z = 0 with normal +z, the near level inside the switch and level 1 past it; the box's face
/// at x = 1500, normal -x, level 1; the frame is `far_skeleton.png` on lavapipe.
///
/// About 16 s on lavapipe: a soak test.
#[test]
#[ignore = "soak"]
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
        let want = u16::from(t >= SWITCH_1);
        assert_eq!(h.level, want, "pixel {i} at t {t}");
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
    let img = svet_render::debug::read_rgba8(&rig.device, &rig.queue, rig.frame.target());
    assert_golden("far_skeleton.png", &img);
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

/// Plan 0033's close review, Finding 1 (the raster's fallback): on the plane under levels 1
/// and 2, one level-1 ring clip chunk under the view, x 128..256 and y 0..128 (its level-2
/// chunk wholly inside level 2's start), held out of the mirror: every pixel whose ray met the
/// ground inside that chunk's footprint (less a level-2 cell at its edges) with the chunk
/// mirrored, at level 1, hits level 2 at z = 0 within one level-2 cell (4 voxels), and none is
/// sky. Released and mirrored again, the same pixels carry level 1. Finding 3's counter
/// (`debug::far_unmirrored_in_view`) reads the held chunk as 1; a second held level-1 chunk past
/// level 2's start (x 512..640, which level 1 does not draw) adds none.
#[test]
fn an_unmirrored_finer_clip_chunk_shows_the_coarser_level() {
    let world = three_world();
    let place = Place {
        focus: VoxelCoord(EYE.map(|v| v as i32)),
        levels: 2,
        clip_window: 8,
        clip_records: 2048,
        budget: 192 << 20,
    };
    let switch = [THREE[0], THREE[1], f32::MAX, 1024.0];
    let Some(mut rig) = rig_at(&world, true, &place, switch) else {
        return;
    };
    let held = svet_world::lod::ClipCoord::new(1, [1, 0, -1]);
    let inside = |p: &[f32; 4]| (132.0..252.0).contains(&p[0]) && (4.0..124.0).contains(&p[1]);
    let mirrored = rig.hits();
    let footprint: Vec<usize> = (0..mirrored.len())
        .filter(|&i| mirrored[i].found && inside(&mirrored[i].p))
        .collect();
    for &i in &footprint {
        assert_eq!(
            mirrored[i].level, 1,
            "pixel {i} mirrored at {:?}",
            mirrored[i].p
        );
    }
    println!("footprint pixels {}", footprint.len());
    assert!(
        footprint.len() > 200,
        "{} footprint pixels",
        footprint.len()
    );
    svet_render::debug::hold_clip(&mut rig.gpu, held, true);
    svet_render::test_support::sync_now(&mut rig.gpu, &world).expect("the mirror fits");
    assert!(!svet_render::debug::clip_mirrored(&rig.gpu, held));
    let hits = rig.hits();
    let mut by = [0usize; 3];
    for &i in &footprint {
        let h = &hits[i];
        assert!(h.found, "pixel {i}: sky where the level-1 chunk is held");
        assert_eq!(h.level, 2, "pixel {i} at {:?}", h.p);
        assert!(h.p[2].abs() <= 4.0 + 1e-3, "pixel {i}: z {}", h.p[2]);
        by[usize::from(h.level)] += 1;
    }
    println!("held: footprint pixels by level {by:?}");
    let holes =
        |rig: &FarRig| svet_render::debug::far_unmirrored_in_view(&rig.frame, &rig.gpu, &world);
    assert_eq!(holes(&rig), 1, "the held ring chunk");
    let past = svet_world::lod::ClipCoord::new(1, [4, 0, -1]);
    svet_render::debug::hold_clip(&mut rig.gpu, past, true);
    svet_render::test_support::sync_now(&mut rig.gpu, &world).expect("the mirror fits");
    let _ = rig.hits();
    assert_eq!(
        holes(&rig),
        1,
        "a held chunk past level 1's end counts none"
    );
    svet_render::debug::hold_clip(&mut rig.gpu, past, false);
    svet_render::debug::hold_clip(&mut rig.gpu, held, false);
    svet_render::test_support::sync_now(&mut rig.gpu, &world).expect("the mirror fits");
    assert!(svet_render::debug::clip_mirrored(&rig.gpu, held));
    let back = rig.hits();
    for &i in &footprint {
        assert!(back[i].found && back[i].level == 1, "pixel {i} released");
    }
}

/// Drains pending near and clip uploads on `gpu` against `world`.
fn sync_all(gpu: &mut GpuWorld, world: &World) {
    while svet_render::test_support::sync_now(gpu, world)
        .expect("the mirror fits")
        .pending_chunks
        > 0
        || svet_render::debug::far_stats(gpu).is_some_and(|s| s.pending > 0)
    {}
}

/// Plan 0033 Phase 4 bar 2 (brief 4a) and Plan 0161 Phase 2 stand-in rule: level 1 generated
/// over a strip that reaches 20 level-1 chunks (2560 voxels) past the eye, with a second box
/// 1500 voxels ahead of the eye moved there. After the focus moves and the mirror syncs with
/// no near chunks around the new eye, the frame hits the moved box at x = 4060 with normal -x
/// and level 1, held level-1 stand-in hits cover `< SWITCH_1 - 16.0` over the unmirrored near
/// chunks (Plan 0161), and the moved windows equal a mirror placed fresh around the new eye on
/// at least 99 % of far pixels with zero hit/miss splits (bar 7). After mirroring the shifted
/// near chunks around the new eye, near chunks take over inside `SWITCH_1 - 16.0` and every
/// remaining level-1 ground hit lies at `t >= SWITCH_1 - 16.0`.
///
/// About 26 s on lavapipe: a soak test.
#[test]
#[ignore = "soak"]
fn the_far_field_follows_the_focus() {
    let shift = 20 * 128;
    let source = PlaneBoxSource::new(GROUND)
        .with_box([1500, -100, 0], [1600, 100, 200], GROUND)
        .with_box([1500 + shift, -100, 0], [1600 + shift, 100, 200], GROUND);
    let world = World::generate(ChunkExtent::new(NEAR.0, NEAR.1), &source, &cave_table());
    world.generate_clip(
        1,
        ChunkExtent::new(LEVEL1.0, [LEVEL1.1[0] + 20, LEVEL1.1[1], LEVEL1.1[2]]),
        MipRule::Half,
        &source,
        4,
    );
    let Some((device, queue)) = software_device(192 << 20) else {
        return;
    };
    let switch = [SWITCH_1, f32::MAX, f32::MAX, 1.0e9];
    let cfg = GpuWorldConfig {
        budget_bytes: 192 << 20,
        clip_window: CLIP_WINDOW,
        clip_records: 2048,
        clip_quads: 4 << 20,
        ..GpuWorldConfig::new(MirrorWindow::Follow { side: 10 })
    };
    let mut gpu = GpuWorld::with_config(&device, &queue, cfg);
    gpu.set_focus(VoxelCoord(EYE.map(|v| v as i32)));
    gpu.set_far(1, switch);
    sync_all(&mut gpu, &world);
    let mut frame = Frame::new(&device, &queue, WIDTH, HEIGHT);
    frame.set_far_field(true, switch);
    svet_render::debug::set_far_seam(&mut frame, 0.0, 0.0);
    let mut rig = FarRig {
        device,
        queue,
        gpu,
        frame,
    };

    let eye = [EYE[0] + shift as f32, EYE[1], EYE[2]];
    rig.gpu.set_focus(VoxelCoord(eye.map(|v| v as i32)));
    sync_all(&mut rig.gpu, &world);
    let far = svet_render::debug::far_stats(&rig.gpu).expect("the far field is set");
    println!("after the move: {far:?}");
    assert_eq!(far.moves, [1, 0, 0]);
    let hits = rig.hits_from(&camera_looking_x(eye));
    let b = &hits[px_index(BOX_PX)];
    assert!(b.found, "the moved box pixel hits");
    assert!(
        (b.p[0] - (1500 + shift) as f32).abs() < 1e-3,
        "x {}",
        b.p[0]
    );
    assert!(near(b.n, [-1.0, 0.0, 0.0]), "normal {:?}", b.n);
    assert_eq!(b.level, 1);
    let (mut ground, mut standin) = (0usize, 0usize);
    for (i, h) in hits.iter().enumerate() {
        if !h.found || h.p[0] >= (1500 + shift) as f32 - 1e-3 {
            continue;
        }
        assert!(h.p[2].abs() < 1e-3, "pixel {i}: ground z {}", h.p[2]);
        assert!(near(h.n, [0.0, 0.0, 1.0]), "pixel {i}: normal {:?}", h.n);
        assert_eq!(h.level, 1, "pixel {i} at t {}", h.p[3]);
        standin += usize::from(h.p[3] < SWITCH_1 - 16.0);
        ground += 1;
    }
    println!("ground hits after move (unmirrored near): {ground} ({standin} level-1 stand-in)");
    assert!(ground > 1000 && standin > 0, "{ground} / {standin}");

    // Bar 7's claim headless: the moved windows hit as levels placed around the new eye.
    let place = Place {
        focus: VoxelCoord(eye.map(|v| v as i32)),
        levels: 1,
        clip_window: CLIP_WINDOW,
        clip_records: 2048,
        budget: 192 << 20,
    };
    let Some(placed) = rig_at(&world, true, &place, switch) else {
        return;
    };
    let fresh = placed.hits_from(&camera_looking_x(eye));
    let (mut far_px, mut same, mut split) = (0, 0, 0);
    for (a, b) in hits.iter().zip(&fresh) {
        split += usize::from(a.found != b.found);
        if a.found || b.found {
            far_px += 1;
            same += usize::from(a.found && b.found && (a.p[3] - b.p[3]).abs() < 1e-3);
        }
    }
    println!("moved against placed: {same} of {far_px} far pixels equal, {split} hit in one only");
    assert_eq!(split, 0, "pixels a hit in one and a miss in the other");
    assert!(same * 100 >= far_px * 99, "{same} of {far_px}");

    // Mirror the shifted near chunks around the new eye: level 0 takes over inside
    // `SWITCH_1 - 16.0` and every remaining level-1 ground hit lies at `>= SWITCH_1 - 16.0`.
    let shift_chunks = shift / 64;
    let shifted_near = ChunkExtent::new(
        [NEAR.0[0] + shift_chunks, NEAR.0[1], NEAR.0[2]],
        [NEAR.1[0] + shift_chunks, NEAR.1[1], NEAR.1[2]],
    );
    {
        let mut store = world.store().write_lock();
        for c in shifted_near.coords() {
            let mut ch = svet_world::layout::Chunk::default();
            svet_world::WorldSource::chunk(&source, c, &mut ch);
            store.insert(c, std::sync::Arc::new(std::sync::RwLock::new(ch)));
        }
    }
    sync_all(&mut rig.gpu, &world);
    let after_near = rig.hits_from(&camera_looking_x(eye));
    let b2 = &after_near[px_index(BOX_PX)];
    assert!(b2.found && b2.level == 1, "moved box still hits at level 1");
    let (mut near_ground, mut far_ground) = (0usize, 0usize);
    for (i, h) in after_near.iter().enumerate() {
        if !h.found || h.p[0] >= (1500 + shift) as f32 - 1e-3 {
            continue;
        }
        assert!(h.p[2].abs() < 1e-3, "pixel {i}: ground z {}", h.p[2]);
        assert!(near(h.n, [0.0, 0.0, 1.0]), "pixel {i}: normal {:?}", h.n);
        if h.level == 0 {
            near_ground += 1;
        } else {
            assert_eq!(h.level, 1, "pixel {i} at t {}", h.p[3]);
            assert!(h.p[3] >= SWITCH_1 - 16.0, "pixel {i} at t {}", h.p[3]);
            far_ground += 1;
        }
    }
    println!("after shifted near mirror: {near_ground} level-0, {far_ground} level-1 ground hits");
    assert!(
        near_ground > 0 && far_ground > 1000,
        "{near_ground} / {far_ground}"
    );
}

/// Plan 0033 Phase 1 bar 2: with the near store baked and counted, no face misses it, and
/// every level-1 pixel's emissive sample is exactly 0.
///
/// About 16 s on lavapipe: a soak test.
#[test]
#[ignore = "soak"]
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
///
/// About 11 s on lavapipe: a soak test.
#[test]
#[ignore = "soak"]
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
///
/// About 64 s on lavapipe: a soak test.
#[test]
#[ignore = "soak"]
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

/// Plan 0160 Phase 3: `--source outdoor --castle --far-field on` fills all three clip levels
/// past the fortress with nonzero hits on levels 1, 2 and 3 on lavapipe (`< 9 s`).
#[test]
fn stamped_castle_fills_all_three_clip_levels() {
    use flythrough::castle;
    use flythrough::outdoor::OutdoorSource;

    let hills = OutdoorSource::new(1);
    let site = castle::Site::hills(|x, y| hills.height(x, y));
    let table = flythrough::outdoor_castle_materials();
    let stone = castle::stone_row(&table).expect("castle stone row");
    // Stamp the church + west towers over the outdoor hills so intersecting coarse clip chunks
    // composite real fortress prefabs while keeping test setup well under 9 s on lavapipe.
    let file = castle::fortress_vox_where(
        site.fortress,
        4,
        site.tiles_meeting(site.world([80, 180, -100]), site.world([420, 420, 640])),
    );
    let placements =
        castle::castle_prefabs_on(&file, &site, stone).expect("every castle index mapped");
    drop(file);
    assert!(!placements.is_empty());
    let source = flythrough::castle_stamped(hills, &site, stone, placements);

    // Skyline viewpoint pitched level across the fortress toward the distant hills.
    let (eye_v, yaw_deg, _) = castle::CastleShot::Skyline.pose_on(&site);
    let eye = eye_v.map(|v| v as f32 + 0.5);
    let c = eye_v.map(|v| v.div_euclid(64));
    let near = ChunkExtent::new(c, c.map(|v| v + 2));
    let world = World::generate(near, &source, &table);
    for level in 1..=3u8 {
        let span = 64 << level;
        let cc = eye_v.map(|v| v.div_euclid(span));
        let extent = ChunkExtent::new([cc[0], cc[1], cc[2] - 1], [cc[0] + 5, cc[1] + 5, cc[2] + 2]);
        world.generate_clip(level, extent, MipRule::Half, &source, 4);
    }
    let place = Place {
        focus: VoxelCoord(eye_v),
        levels: 3,
        clip_window: 8,
        clip_records: 8192,
        budget: 256 << 20,
    };
    let switch = [64.0, 512.0, 1024.0, 4096.0];
    let camera = svet_render::Camera {
        position: eye.into(),
        yaw: (yaw_deg as f32).to_radians(),
        pitch: (-4.0_f32).to_radians(),
        vfov: 70.0_f32.to_radians(),
    };
    let Some(rig) = rig_at(&world, true, &place, switch) else {
        return;
    };
    let hits = rig.hits_from(&camera);
    let mut by_level = [0usize; 4];
    for h in &hits {
        if h.found {
            by_level[usize::from(h.level)] += 1;
        }
    }
    println!("stamped castle far-field hits by level: {by_level:?}");
    for level in 1..=3usize {
        assert!(
            by_level[level] > 0,
            "level {level} must have nonzero far-field hits past the fortress: {by_level:?}"
        );
    }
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
/// lighting pixel's level and normal are those of the full pixel of its block whose hit it took,
/// found by its position.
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
    /// Over every post-visit frame (and rest frames at A after frame 0), the pixels at level 1 or
    /// more at `t >= s + ramp` whose accumulated rgb differs from the pre-visit `t_far` baseline
    /// at the matching camera pose (Plan 0153 folds deterministic far sky into `accum`, so any
    /// drift marks leaked near-store light); those of them aged `FALLBACK_CAP` or more; the first
    /// frame with one.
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
    let mut path: Vec<([f32; 3], u8, usize)> = vec![(at(70), 5, 70); pre];
    path.extend(std::iter::repeat_n((a, 0, 0), rests[0]));
    path.extend((1..=70).map(|k| (at(k), 1, k as usize)));
    path.extend(std::iter::repeat_n((at(70), 2, 70), rests[1]));
    path.extend((0..70).rev().map(|k| (at(k), 3, k as usize)));
    path.extend(std::iter::repeat_n((a, 4, 0), rests[2]));
    let grid = svet_render::debug::accumulated(&frame).size();
    let light = [grid.width, grid.height];
    let mut base_rest: Vec<Vec<[f32; 3]>> = Vec::with_capacity(rests[0]);
    let mut base_flight: Vec<Option<Vec<[f32; 3]>>> = vec![None; 71];
    let mut phase4_i = 0usize;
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
    for (i, &(eye, phase, k)) in path.iter().enumerate() {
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
        // Record the pre-visit deterministic `t_far` baseline on the initial rest at A (`phase 0`)
        // and each step of the flight in (`phase 1`), before the patch enters the near store. On
        // the flight back (`phase 3`, matching `still_n = 0` at eye `k`) and return rest at A
        // (`phase 4`, matching `still_n` at eye A), every far pixel past `s + ramp` must match its
        // pre-visit baseline within f16 rounding (`1e-4`), proving zero near-store light leaked
        // across the seam.
        if phase == 0 {
            base_rest.push(px.iter().map(|x| x.acc).collect());
        } else if phase == 1 && pass {
            base_flight[k] = Some(px.iter().map(|x| x.acc).collect());
        } else if phase == 3 || phase == 4 {
            let base: &[[f32; 3]] = if !pass {
                base_rest.last().expect("pre-visit rest baseline")
            } else if phase == 3 {
                if k == 0 {
                    &base_rest[0]
                } else {
                    base_flight[k]
                        .as_deref()
                        .expect("pre-visit flight baseline recorded for pose")
                }
            } else {
                let idx = (phase4_i + 1).min(base_rest.len() - 1);
                phase4_i += 1;
                &base_rest[idx]
            };
            for (idx, x) in px.iter().enumerate() {
                if past_s(x)
                    && x.p[3] >= ramp_end
                    && (0..3).any(|c| (x.acc[c] - base[idx][c]).abs() > 1e-4)
                {
                    r.kept.0 += 1;
                    r.kept.1 += usize::from(x.age >= FALLBACK_CAP);
                    r.kept.2.get_or_insert(i);
                }
            }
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
/// [`Scene::Away`] at `size` with the ramp `ramp`: bar 8 ([`assert_bites`]); on the flight back
/// and return rest at A every hit at level 1 or more at `t >= s + ramp` matches its pre-visit
/// `t_far` baseline (zero near-store light leaked into `accum`), every patch pixel in the ramp has
/// accumulated rgb over 0 and every patch pixel has direct rgb 0.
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

/// Plan 0033 brief 11h (bars 8 and 9) and brief 11i (bar 13), the smaller size (160 x 90) and
/// the 64-voxel ramp: a far record keeps no light from its time in the store, and the store's
/// light has no history. After a pass from A in to a rest with the shaded patch inside `s`
/// (store pixels, accumulated over 0) and back to A, no pixel hit at level 1 or more past the
/// ramp deviates from its pre-visit folded `t_far` baseline on the way back or after returning,
/// though at least half the patch's pixels past `s` took the store pixels' histories; in the ramp
/// the store's share is the accumulated part, and no patch pixel's direct part (no key term on
/// the shaded patch) holds light.
///
/// About 21 s on lavapipe: a soak test.
#[test]
#[ignore = "soak"]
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

/// Plan 0033 brief 11i (bars 12 and 14), the smaller size (160 x 90) and no ramp: no sun leaks
/// into cast shadow at the seam. The patch looks at the sun from a wall's shadow; on the pass
/// from A in to a rest inside `s` and back, where its pixels turn from far records (the key
/// ray's mean in their key slot) to store pixels (the column horizon's tag) and back, no patch
/// pixel's direct part holds light on any frame, at rest or in motion.
///
/// About 19 s on lavapipe: a soak test.
#[test]
#[ignore = "soak"]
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

/// Plan 0033 brief 11j (bar 19), the smaller arm (160 x 90, 24 frames): a far rest is still under
/// the upscaler's jitter. With the Walled rig's camera still at A under FSR 2, the
/// far records on the band along the wall's shadow edge (whose key slot, the horizon read from
/// the jittered hit, moves with the jitter) step by at most 0.25 of the band's largest direct luminance from the eighth frame:
/// the direct part's and the key's means run while the view is still.
///
/// About 17 s on lavapipe: a soak test.
#[test]
#[ignore = "soak"]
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

/// Brief 4b's three levels: `r_full` 4 and `r_clip` 6, so `s_1` 128, `s_2` 512, `s_3` 1024 and
/// the far limit 2048 voxels; the hit pass's starts are `s_k - w_k / 2` (the fly-through's
/// `switch_t`).
const THREE: [f32; 4] = [96.0, 448.0, 896.0, 2048.0];

/// The plane with the near store over [`NEAR`] and levels 1 to 3 generated over each level's
/// ball of `r_clip` 6 around the eye (two clip chunks deep about z 0).
fn three_world() -> World {
    let source = PlaneBoxSource::new(GROUND);
    let world = World::generate(ChunkExtent::new(NEAR.0, NEAR.1), &source, &cave_table());
    for k in 1..=3 {
        world.generate_clip(
            k,
            ChunkExtent::new([-6, -6, -1], [6, 6, 1]),
            MipRule::Half,
            &source,
            4,
        );
    }
    world
}

/// [`three_world`] mirrored with levels 1 to 3 around the eye, drawn at `switch`.
fn three_rig(world: &World, switch: [f32; 4]) -> Option<FarRig> {
    let place = Place {
        focus: VoxelCoord(EYE.map(|v| v as i32)),
        levels: 3,
        clip_window: 8,
        clip_records: 2048,
        budget: 192 << 20,
    };
    rig_at(world, true, &place, switch)
}

/// Bar 1's claims on `hits`, the hard switch at `s1` (level 1 from there): every hit on the
/// plane at z = 0 with normal +z, none past the far limit; level 0 nearer than `s1`, level 1 on
/// [`s1`, 384), 2 on [512, 768) and 3 from 1024; [384, 512) and [768, 1024) are the rings'
/// overlaps, either level. Returns the hits per level.
fn assert_three_levels(hits: &[Px], s1: f32) -> [usize; 4] {
    let mut by = [0usize; 4];
    for (i, h) in hits.iter().enumerate() {
        if !h.found {
            continue;
        }
        let t = h.p[3];
        assert!(h.p[2].abs() < 1e-3, "pixel {i}: a hit at z {}", h.p[2]);
        assert!(near(h.n, [0.0, 0.0, 1.0]), "pixel {i}: normal {:?}", h.n);
        assert!(
            t <= THREE[3],
            "pixel {i}: a hit at t {t} past the far limit"
        );
        let want = match t {
            t if t < s1 => Some(0),
            t if t < 384.0 => Some(1),
            t if (512.0..768.0).contains(&t) => Some(2),
            t if t >= 1024.0 => Some(3),
            _ => None,
        };
        if let Some(w) = want {
            assert_eq!(h.level, w, "pixel {i} at t {t}");
        }
        by[usize::from(h.level)] += 1;
    }
    by
}

/// Plan 0033 Phase 4 bar 1 (brief 4b): the plane under three levels from 20.5 voxels up,
/// looking +x, splits by distance into the near level and levels 1 to 3 under the ring rule
/// (`far_raster.wgsl`), with the hard switch (on the raster the ring's edge stands in place of
/// the band); no hit lies past the far limit.
#[test]
fn three_levels_switch_by_distance() {
    let world = three_world();
    let Some(rig) = three_rig(&world, THREE) else {
        return;
    };
    let by = assert_three_levels(&rig.hits(), THREE[0]);
    println!("hits by level {by:?}");
    assert!(by.iter().all(|&n| n > 0), "every level hit: {by:?}");
}

/// Plan 0033 Phase 4 bar 3 (brief 4b): the scene of bar 1 with `r_full` 3 in place of 4 (the
/// fly-through's `switch_t` at `set_radii(3, 3)`: `s_1` 64, the hard switch at 32): level 1
/// from 32 and no level-0 hit past it; back at `r_full` 4 the claims of bar 1 hold again.
#[test]
fn the_first_switch_follows_the_live_r_full() {
    let world = three_world();
    let Some(mut rig) = three_rig(&world, THREE) else {
        return;
    };
    let r3 = [32.0, THREE[1], THREE[2], THREE[3]];
    for (switch, s1) in [(r3, 32.0), (THREE, THREE[0])] {
        rig.gpu.set_far(3, switch);
        rig.frame.set_far_field(true, switch);
        let by = assert_three_levels(&rig.hits(), s1);
        println!("switch {switch:?}: hits by level {by:?}");
        assert!(by[1] > 0, "{by:?}");
    }
}

/// Plan 0033 Phase 4 bar 4 (brief 4b): on the 1-in-4 slope `z < x / 4` under a sun 45 degrees
/// up, every level-1 hit off the box lies within one level-1 cell (2 voxels) of the plane, and
/// the clip normal's mean angle to the plane's normal (14.04 degrees from +z) is under 20
/// degrees (13.10 read on lavapipe at the close review).
#[test]
fn the_clip_normal_follows_a_slope() {
    let world = slope_world();
    let Some(mut rig) = far_rig(&world, true, 1) else {
        return;
    };
    sun::set_sun(&mut rig, 45.0);
    let normal = {
        let l = 17f32.sqrt();
        [-1.0 / l, 0.0, 4.0 / l]
    };
    let hits = rig.hits();
    let (mut sum, mut n) = (0.0f64, 0usize);
    for (i, h) in hits.iter().enumerate() {
        let [x, y, z, _] = h.p;
        let on_box = (598.0..652.0).contains(&x) && y.abs() < 42.0;
        if !h.found || h.level != 1 || on_box {
            continue;
        }
        let off = (4.0 * z - x).abs() / 17f32.sqrt();
        assert!(off <= 2.0 + 1e-3, "pixel {i}: {off} voxels off the plane");
        let c = (0..3)
            .map(|k| h.n[k] * normal[k])
            .sum::<f32>()
            .clamp(-1.0, 1.0);
        sum += f64::from(c.acos().to_degrees());
        n += 1;
    }
    assert!(n > 1000, "{n} level-1 hits");
    let mean = sum / n as f64;
    println!("mean angle to the slope's normal: {mean:.2} degrees");
    assert!(mean < 20.0, "{mean:.2} degrees");
}

/// Plan 0136 Phase 1's lavapipe reading (item 4), run by hand:
/// `--run-ignored only -E 'test(=reading::two_arms_at_rest)'`.
mod reading {
    use super::*;
    use svet_render::settings::{Fsr2Settings, UpscalerKind};

    /// Half the band about `s` that splits near, band and far at this scene's scale, voxels.
    const BAND: f32 = 16.0;
    /// The luma change that counts, of 255.
    const STEP: f64 = 4.0;
    /// A dot's luma over every pixel of its 5 x 5 ring, of 255.
    const DOT: f64 = 48.0;
    /// The rest's frames, and the first pair counted.
    const FRAMES: usize = 32;
    const FROM: usize = 8;

    /// The display's 8-bit luma (Rec. 709 weights).
    fn luma8(rgba: &[u8]) -> Vec<f64> {
        rgba.chunks_exact(4)
            .map(|p| 0.2126 * f64::from(p[0]) + 0.7152 * f64::from(p[1]) + 0.0722 * f64::from(p[2]))
            .collect()
    }

    /// The rest of [`far_rest_jitter`]'s rig (the walled slope from [`PASS_A`] pitched 0.2 down,
    /// FSR 2 at the output size, 8 phases) at `size` with the
    /// filter `filter`: per class (near, band, far by `t` about [`SWITCH_1`]) the display pixels
    /// and the share of frame pairs from [`FROM`] whose luma moves over [`STEP`]; and the dots,
    /// far pixels past `s + 64` whose luma stands [`DOT`] over all 16 of their 5 x 5 ring.
    fn arm(size: [u32; 2], filter: bool) -> Option<([[u64; 2]; 3], u64)> {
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
        frame.set_lighting(svet_render::settings::Lighting {
            filter,
            ..frame.settings().lighting
        });
        let camera = svet_render::Camera {
            pitch: -0.2,
            ..camera_looking_x(PASS_A)
        };
        let (out, int) = (frame.output_size(), frame.internal_size());
        let (w, h) = (out[0] as usize, out[1] as usize);
        let t_at = |pos: &[[f32; 4]], i: usize| {
            let (x, y) = ((i % w) as u32, (i / w) as u32);
            let ix = ((x as f32 + 0.5) * int[0] as f32 / out[0] as f32) as u32;
            let iy = ((y as f32 + 0.5) * int[1] as f32 / out[1] as f32) as u32;
            pos[(iy * int[0] + ix) as usize][3]
        };
        let (mut sums, mut dots, mut prev) = ([[0u64; 2]; 3], 0u64, None::<Vec<f64>>);
        for k in 0..FRAMES {
            frame.render_once(&rig.gpu, &camera, &LightSettings::default());
            let lum = luma8(&frame.read_rgba8());
            if k < FROM {
                prev = Some(lum);
                continue;
            }
            let pos = svet_render::debug::read_rgba32f(
                &rig.device,
                &rig.queue,
                svet_render::debug::hit_positions(&frame),
            );
            for i in 0..w * h {
                let t = t_at(&pos, i);
                if t > 1.0e30 {
                    continue;
                }
                let class = usize::from(t >= SWITCH_1 - BAND) + usize::from(t >= SWITCH_1 + BAND);
                let c = &mut sums[class];
                c[0] += 1;
                c[1] += u64::from((lum[i] - prev.as_ref().map_or(lum[i], |p| p[i])).abs() > STEP);
                let (x, y) = (i % w, i / w);
                if t >= SWITCH_1 + 64.0 && (2..w - 2).contains(&x) && (2..h - 2).contains(&y) {
                    let ring = (-2i64..=2)
                        .flat_map(|dy| (-2i64..=2).map(move |dx| (dx, dy)))
                        .filter(|(dx, dy)| dx.abs() == 2 || dy.abs() == 2);
                    let j =
                        |dx: i64, dy: i64| (y as i64 + dy) as usize * w + (x as i64 + dx) as usize;
                    dots += u64::from(
                        ring.into_iter()
                            .all(|(dx, dy)| lum[i] - lum[j(dx, dy)] >= DOT),
                    );
                }
            }
            prev = Some(lum);
        }
        Some((sums, dots))
    }

    /// The two arms at rest: the filter on and off; the changed share per class and the dots,
    /// printed (no assertion: a reading).
    #[test]
    #[ignore = "soak"]
    fn two_arms_at_rest() {
        let size = [160, 90];
        for (name, filter) in [("filter on", true), ("filter off", false)] {
            let Some((sums, dots)) = arm(size, filter) else {
                return;
            };
            let share = |c: [u64; 2]| 100.0 * c[1] as f64 / c[0].max(1) as f64;
            println!(
                "reading {size:?} {name}: near {} px {:.3} %, band {} px {:.3} %, far {} px {:.3} % over {STEP}/255 over {} pairs; dots {dots}",
                sums[0][0] / (FRAMES - FROM) as u64,
                share(sums[0]),
                sums[1][0] / (FRAMES - FROM) as u64,
                share(sums[1]),
                sums[2][0] / (FRAMES - FROM) as u64,
                share(sums[2]),
                FRAMES - FROM
            );
        }
    }

    /// Runs one 2 km jump fill episode for [`jump_2km_fill`].
    #[allow(
        clippy::disallowed_methods,
        clippy::too_many_arguments,
        reason = "manual timing reading helper in mod reading"
    )]
    fn jump_2km_scene<S: svet_world::WorldSource + Send + Sync + 'static>(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        adapter: &str,
        workers: usize,
        name: &str,
        table: svet_world::MaterialTable,
        source: std::sync::Arc<S>,
        pose_a: [f32; 5],
        pose_b: [f32; 5],
    ) {
        use std::sync::Arc;
        use std::time::{Duration, Instant};
        use svet_render::{Profile, bake::ChunkWork};
        use svet_runtime::far::{
            FarFillTimes, R_CLIP, VIEW_MARGIN_DEG, clip_residency, far_mirror_config, stream_view,
            switch_t,
        };
        use svet_runtime::startup::far_ground;
        use svet_world::persist::PersistConfig;
        use svet_world::stream::{Footprint, Residency, StreamConfig, Streamer, chunks_in_ball};

        let size = [1920u32, 1080];
        let pace = Duration::from_micros(16_667);
        let cam_of = |[x, y, z, yaw, pitch]: [f32; 5]| svet_render::Camera {
            position: svet_render::glam::Vec3::new(x, y, z),
            yaw: yaw.to_radians(),
            pitch: pitch.to_radians(),
            vfov: 70.0_f32.to_radians(),
        };
        let cam_a = cam_of(pose_a);
        let cam_b = cam_of(pose_b);
        let eye_a = VoxelCoord([pose_a[0] as i32, pose_a[1] as i32, pose_a[2] as i32]);
        let eye_b = VoxelCoord([pose_b[0] as i32, pose_b[1] as i32, pose_b[2] as i32]);
        let clip = clip_residency(Profile::Floor);
        let residency = Residency {
            r_full: 16,
            r_lod: 16,
            hysteresis: 1,
            clip: Some(clip),
        };
        let switch = switch_t(residency.r_full, clip.r_clip, clip.levels);
        let (_, mut res) = World::new(&table).into_writer();
        let world = Arc::clone(res.world());
        let mut streamer = Streamer::new(
            source,
            StreamConfig {
                residency,
                workers,
                persist: PersistConfig::default(),
            },
        );
        let work = ChunkWork::new(&world.materials());
        streamer.set_prep(Some(Arc::new(work)));
        streamer.set_priority(Some(Footprint { half: 1, reach: 4 }));
        let mut gpu = GpuWorld::with_config(
            device,
            queue,
            far_mirror_config(
                GpuWorldConfig {
                    budget_bytes: 512 << 20,
                    sync_budget_time: Some(Duration::from_millis(6)),
                    ..GpuWorldConfig::new(MirrorWindow::Follow {
                        side: 2 * (residency.r_full + 1) + 1,
                    })
                },
                Profile::Floor,
            ),
        );
        gpu.set_focus(eye_a);
        gpu.set_far(clip.levels, switch);

        // Warm up pose A: coarsest in view mirrored so the jump evicts a live far field.
        let view_a = stream_view(&cam_a, size, VIEW_MARGIN_DEG);
        let tight_a = stream_view(&cam_a, size, 0.0);
        let mut warm_l3 = far_ground(3, R_CLIP, eye_a, &tight_a);
        streamer.set_view(Some(view_a));
        while !warm_l3.is_empty() {
            streamer.update(&[eye_a]);
            let ev = streamer.poll(&mut res);
            gpu.apply_events(&ev);
            gpu.set_focus(eye_a);
            svet_render::test_support::sync_now(&mut gpu, &world).expect("mirror fits");
            warm_l3.retain(|&at| !svet_render::debug::clip_mirrored(&gpu, at));
            std::thread::sleep(Duration::from_millis(1));
        }
        let cols_before = svet_render::debug::far_stats(&gpu).map_or(0, |s| s.columns_written);

        // Execute 2 km jump to pose B and time in-view + per-level full-ball fill.
        let view_b = stream_view(&cam_b, size, VIEW_MARGIN_DEG);
        let tight_b = stream_view(&cam_b, size, 0.0);
        let mut in_view: [Vec<_>; 3] =
            std::array::from_fn(|i| far_ground((i + 1) as u8, R_CLIP, eye_b, &tight_b));
        let in_view_totals = [in_view[0].len(), in_view[1].len(), in_view[2].len()];
        let mut in_view_ms: [Option<u64>; 3] = [None; 3];
        let mut fill_times = FarFillTimes::default();
        let ball = chunks_in_ball(R_CLIP) as usize;
        let t0 = Instant::now();
        streamer.set_view(Some(view_b));
        let mut frames = 0u32;
        loop {
            let frame_t = Instant::now();
            streamer.update(&[eye_b]);
            let ev = streamer.poll(&mut res);
            gpu.apply_events(&ev);
            gpu.set_focus(eye_b);
            svet_render::test_support::sync_now(&mut gpu, &world).expect("mirror fits");
            frames += 1;
            let ms = t0.elapsed().as_millis() as u64;
            for l in 0..3 {
                if in_view_ms[l].is_none() {
                    in_view[l].retain(|&at| !svet_render::debug::clip_mirrored(&gpu, at));
                    if in_view[l].is_empty() {
                        in_view_ms[l] = Some(ms);
                    }
                }
            }
            if let Some(pending) = gpu.far_pending_by_level() {
                let st = streamer.stats();
                fill_times.record(clip.levels, ball, st.resident_clip, pending, ms);
            }
            if fill_times.level_ms.iter().all(Option::is_some) || ms >= 90_000 {
                break;
            }
            if let Some(rem) = pace.checked_sub(frame_t.elapsed()) {
                std::thread::sleep(rem);
            }
        }
        let st_after = svet_render::debug::far_stats(&gpu).expect("far stats");
        let cols_jump = st_after.columns_written.saturating_sub(cols_before);
        let all_view_ms = in_view_ms.iter().flatten().copied().max();
        println!(
            "jump_2km [{name}] ({adapter}, {workers}w, {frames}f): in_view_totals={in_view_totals:?} | coarsest(L3)_view={:?} ms, all_view={all_view_ms:?} ms (L1={:?}, L2={:?}, L3={:?}) | balls: {} | columns_written={cols_jump}, uploaded={}, free={}, deferred={}",
            in_view_ms[2],
            in_view_ms[0],
            in_view_ms[1],
            in_view_ms[2],
            fill_times.format_levels(clip.levels),
            st_after.uploaded,
            st_after.free,
            st_after.deferred_syncs,
        );
    }

    /// Plan 0161 Phase 3 reading: measures post-jump fill times after a 2 km (`+20 000` voxel)
    /// focus jump on both `outdoor` (sparse trees) and `ruins` (vegetated canyon) at `Floor`
    /// (`1920x1080`, `r_full=16`, `r_clip=22`, 3 clip levels, 6 ms sync budget): coarsest
    /// in-view (`<= 3 s` bar), every level in-view (`<= 25 s` bar), per-level full balls
    /// (`FarFillTimes`), and `columns_written`. Run in release on RTX:
    /// `SVET_TEST_ADAPTER=rtx cargo test --release -p flythrough --test gpu_far_field reading::jump_2km_fill -- --ignored --nocapture`.
    #[test]
    #[ignore]
    fn jump_2km_fill() {
        use std::sync::Arc;
        let Some((device, queue, adapter)) = reading_device(768 << 20) else {
            return;
        };
        let workers = svet_render::ThreadPlan::here(None).workers;
        let outdoor_src = Arc::new(flythrough::trees::ForestSource::new(
            flythrough::outdoor::OutdoorSource::new(1),
            flythrough::trees::TreeDensity::Sparse,
        ));
        jump_2km_scene(
            &device,
            &queue,
            &adapter,
            workers,
            "outdoor",
            flythrough::outdoor_materials(),
            outdoor_src,
            [0.0, 0.0, 180.0, 0.0, -12.0],
            [20_000.0, 0.0, 180.0, 0.0, -12.0],
        );
        let ruins_src = Arc::new(ruins::vegetated(ruins::RuinsSource::standalone(1)));
        jump_2km_scene(
            &device,
            &queue,
            &adapter,
            workers,
            "ruins",
            ruins::materials(),
            ruins_src,
            [-3449.9, 2930.7, 842.0, 327.0, -15.0],
            [16550.1, 2930.7, 842.0, 327.0, -15.0],
        );
    }
}
