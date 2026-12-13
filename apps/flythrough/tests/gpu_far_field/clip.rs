//! The far field while it fills (Plan 0139): what the raster draws beside a clip chunk that has
//! not arrived. A plateau of stone under a one-cell cap, some of its clip chunks held out of the
//! mirror: the cut through the stone is never on screen.

use super::*;
use svet_world::lod::ClipCoord;

/// The plateau's inside. Its cap and the ground are [`GROUND`].
const STONE: MaterialId = flythrough::cave::ORE;
/// The plateau, min and max exclusive: 400 voxels ahead of the eye, 512 square, 200 high. Its
/// cap is one level-1 cell (2 voxels) on the top and the four walls.
const PLATEAU: ([i32; 3], [i32; 3]) = ([400, -256, 0], [912, 256, 200]);
/// The level-1 clip chunks the plateau stands in.
const PLATEAU_CLIPS: ([i32; 3], [i32; 3]) = ([3, -2, 0], [8, 2, 2]);

/// The plane with the capped plateau, the near store generated and level 1 over x -512..1536,
/// y -768..768, z -128..384.
fn plateau_world() -> World {
    let (lo, hi) = PLATEAU;
    let source = PlaneBoxSource::new(GROUND)
        .with_box(lo, hi, GROUND)
        .with_box(
            [lo[0] + 2, lo[1] + 2, lo[2]],
            [hi[0] - 2, hi[1] - 2, hi[2] - 2],
            STONE,
        );
    let world = World::generate(ChunkExtent::new(NEAR.0, NEAR.1), &source, &cave_table());
    world.generate_clip(
        1,
        ChunkExtent::new([-4, -6, -1], [12, 6, 3]),
        MipRule::Half,
        &source,
        4,
    );
    world
}

/// One frame from the eye looking +x: each pixel's hit position and record words.
fn frame_of(rig: &FarRig) -> (Vec<[f32; 4]>, Vec<[u16; 4]>) {
    rig.frame
        .render(&rig.gpu, &camera_looking_x(EYE), &LightSettings::at_eye());
    (
        svet_render::debug::read_rgba32f(
            &rig.device,
            &rig.queue,
            svet_render::debug::hit_positions(&rig.frame),
        ),
        svet_render::debug::read_rgba16u(
            &rig.device,
            &rig.queue,
            svet_render::debug::hit_records(&rig.frame),
        ),
    )
}

/// The pixels of `frame` that hit `material`.
fn pixels_of(frame: &(Vec<[f32; 4]>, Vec<[u16; 4]>), material: MaterialId) -> usize {
    frame
        .1
        .iter()
        .filter(|r| r[3] & 1 != 0 && r[2] == material)
        .count()
}

/// The hash of a frame's hit positions and records.
fn frame_hash(frame: &(Vec<[f32; 4]>, Vec<[u16; 4]>)) -> u64 {
    let mut bytes = Vec::new();
    for (p, r) in frame.0.iter().zip(&frame.1) {
        bytes.extend(p.iter().flat_map(|v| v.to_bits().to_le_bytes()));
        bytes.extend(r.iter().flat_map(|v| v.to_le_bytes()));
    }
    fnv(&bytes)
}

/// Holds (or releases) the plateau's clip chunks `pick` chooses and syncs.
fn hold(rig: &mut FarRig, world: &World, on: bool, pick: impl Fn([i32; 3]) -> bool) -> usize {
    let mut n = 0;
    for c in ChunkExtent::new(PLATEAU_CLIPS.0, PLATEAU_CLIPS.1).coords() {
        if pick(c.0) {
            svet_render::debug::hold_clip(&mut rig.gpu, ClipCoord::new(1, c.0), on);
            n += 1;
        }
    }
    for _ in 0..3 {
        svet_render::test_support::sync_now(&mut rig.gpu, world).expect("the mirror fits");
    }
    n
}

/// The frame of [`plateau_world`] with nothing held, as a far field draws it that shows every
/// side beside every neighbour and meshes the uniform chunks against theirs: [`frame_hash`]
/// on lavapipe. The collapse of a side beside an absent or uniform solid chunk changes no
/// pixel of a whole plateau (Plan 0139 Phase 2).
const WHOLE_HASH: u64 = 0xc624_0bd2_3be4_58f3;

/// Plan 0139 Phase 2: the plateau seen from the side. With nothing held, no pixel is stone
/// (the cap covers it) and the frame is [`WHOLE_HASH`]'s, exact. With every
/// other clip chunk of the plateau held out of the mirror (a checkerboard, half of them), so
/// that every clip chunk left stands beside held ones on all its sides, 0 pixels are stone,
/// exact: no side is drawn beside an absent clip chunk (a far field that draws them shows
/// the cut sides of the held chunks' neighbours as stone). Released, the frame is the first
/// one again.
///
/// Printed, no bar: the stone pixels with the half of the plateau at y >= 0 held, and with
/// its two columns of clip chunks nearest the eye held, where the chunks left stand beside
/// each other. A ray that enters one through its collapsed side meets the side its mirrored
/// neighbour draws toward it; the eye is half a voxel off the plane y = 0, so only the second
/// hold puts absent chunks in front of the ones left.
#[test]
fn a_held_back_neighbor_shows_no_side() {
    let world = plateau_world();
    let place = Place {
        focus: VoxelCoord(EYE.map(|v| v as i32)),
        levels: 1,
        clip_window: CLIP_WINDOW,
        clip_records: 2048,
        budget: 192 << 20,
    };
    let Some(mut rig) = rig_at(&world, true, &place, [SWITCH_1, f32::MAX, f32::MAX, 1.0e9]) else {
        return;
    };
    let whole = frame_of(&rig);
    let wall = whole
        .0
        .iter()
        .zip(&whole.1)
        .filter(|(p, r)| r[3] & 1 != 0 && (p[0] - PLATEAU.0[0] as f32).abs() < 1e-3)
        .count();
    println!(
        "whole: {wall} wall pixels, {} stone, hash {:#018x}",
        pixels_of(&whole, STONE),
        frame_hash(&whole)
    );
    assert!(wall > 2000, "{wall} pixels of the plateau's wall");
    assert_eq!(pixels_of(&whole, STONE), 0, "the cap covers the stone");
    assert_eq!(frame_hash(&whole), WHOLE_HASH, "the whole plateau's frame");

    let checker = |c: [i32; 3]| (c[0] + c[1] + c[2]).rem_euclid(2) == 1;
    let n = hold(&mut rig, &world, true, checker);
    assert_eq!(n, 20, "half of the plateau's 40 clip chunks");
    let held = frame_of(&rig);
    let wall_held = held
        .0
        .iter()
        .zip(&held.1)
        .filter(|(p, r)| r[3] & 1 != 0 && (p[0] - PLATEAU.0[0] as f32).abs() < 1e-3)
        .count();
    println!(
        "checkerboard held: {wall_held} wall pixels, {} stone",
        pixels_of(&held, STONE)
    );
    assert!(
        wall_held < wall * 3 / 4,
        "the held chunks' wall is gone: {wall_held} of {wall}"
    );
    assert_eq!(pixels_of(&held, STONE), 0, "a side beside an absent chunk");

    hold(&mut rig, &world, false, checker);
    let back = frame_of(&rig);
    assert_eq!(frame_hash(&back), WHOLE_HASH, "released");

    let half = |c: [i32; 3]| c[1] >= 0;
    hold(&mut rig, &world, true, half);
    println!(
        "the half at y >= 0 held: {} stone pixels (a reading)",
        pixels_of(&frame_of(&rig), STONE)
    );
    hold(&mut rig, &world, false, half);
    let near = |c: [i32; 3]| c[0] < 5;
    hold(&mut rig, &world, true, near);
    println!(
        "the near two fifths at x < 640 held: {} stone pixels (a reading)",
        pixels_of(&frame_of(&rig), STONE)
    );
}
