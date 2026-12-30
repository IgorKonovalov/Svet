//! Sub-voxel pool slot conservation, concurrent churn and `free_top` bounds tests
//! (`ADR-0129`, `Plan 0218 Phase 1`).

mod support;

use support::{device, small, sync_now};
use svet_render::debug::set_grass_ring_radius_m;
use svet_render::exposure::Exposure;
use svet_render::glam::Vec3;
use svet_render::internals::{
    SUBVOXEL_DIR_EMPTY, SUBVOXEL_FREE_STACK_LEN, subvoxel_pool_audit, subvoxel_run_clamp,
};
use svet_render::settings::{
    CloudQuality, FoliageDetail, Grass, Lighting, RenderScale, RenderSettings, ToneMap,
    UpscalerChoice, VolumetricQuality, Wind,
};
use svet_render::{Camera, Frame, GpuWorld, LightSettings, MirrorWindow};
use svet_world::{
    AIR, ChunkExtent, EditOp, FIXED_ONE, Fixed3, FnSource, Material, MaterialId, MaterialTable,
    Mode, World, WorldWriter,
};

const W: u32 = 16;
const H: u32 = 16;
const CHUNK_X: i32 = 3;
const CHUNK_Y: i32 = 7;
const X0: i32 = CHUNK_X * 64 + 16;
const X_MID: i32 = CHUNK_X * 64 + 64;
const X1: i32 = CHUNK_X * 64 + 112;
const Y0: i32 = CHUNK_Y * 64 + 16;
const Y_MID: i32 = CHUNK_Y * 64 + 64;
const Y1: i32 = CHUNK_Y * 64 + 112;

fn fixed_pt(p: [i32; 3]) -> Fixed3 {
    Fixed3(p.map(|v| i64::from(v) * FIXED_ONE))
}

fn subvoxel_settings() -> RenderSettings {
    RenderSettings {
        grass: Grass::On,
        foliage_detail: FoliageDetail::Fringes,
        wind: Wind::STILL,
        upscaler: UpscalerChoice::Off,
        scale: RenderScale::One,
        clouds: CloudQuality::Off,
        volumetrics: VolumetricQuality::Off,
        aerial: false,
        bloom_levels: 0,
        lighting: Lighting {
            lamp: false,
            lamp_bounce: false,
            filter: false,
            exposure: Exposure::Manual(0.008),
            tone_map: ToneMap::Aces,
            ..Lighting::default()
        },
        ..RenderSettings::default()
    }
}

/// Builds a 2x2x1 chunk world (`128 x 128 x 64` voxels) with a solid stone foundation (`z < 8`)
/// and the West half (`[X0..X_MID, Y0..Y1]`) initially populated with grass (`z in 8..16`) plus
/// suspended broadleaf canopy bars (`z in 22..25`) while the East half starts empty (`AIR`).
fn initial_churn_world() -> (World, MaterialId, MaterialId) {
    let mut table = MaterialTable::new();
    let stone = table.push(Material {
        albedo: [0.42, 0.40, 0.38],
        ..Material::named("stone")
    });
    let grass = table.push(Material {
        albedo: [0.24, 0.44, 0.16],
        ..Material::named("grass")
    });
    let leaf = table.push(Material {
        albedo: [0.18, 0.38, 0.14],
        ..Material::named("leaf")
    });
    let world = World::generate(
        ChunkExtent::new([CHUNK_X, CHUNK_Y, 0], [CHUNK_X + 2, CHUNK_Y + 2, 1]),
        &FnSource(move |[x, y, z]: [i32; 3]| {
            if z < 8 {
                return stone;
            }
            let in_west = (X0..X_MID).contains(&x) && (Y0..Y1).contains(&y);
            if in_west {
                if z < 16 {
                    return grass;
                }
                if (22..25).contains(&z) && ((y - Y0) & 15) < 8 {
                    return leaf;
                }
            }
            AIR
        }),
        &table,
    );
    (world, grass, leaf)
}

fn apply_and_invalidate(writer: &mut WorldWriter, frame: &mut Frame, op: EditOp) {
    let res = writer.apply(&op).expect("apply churn edit op");
    if let Some((min_v, max_v)) = res.aabb {
        frame.invalidate(min_v.0, max_v.0);
    }
}

/// Plants grass (`z in 8..16`) and two broadleaf canopy bars (`z in 22..25`) inside `[x0..x1, y0..y1]`.
fn plant_region(
    writer: &mut WorldWriter,
    frame: &mut Frame,
    [x0, x1]: [i32; 2],
    [y0, y1]: [i32; 2],
    grass: MaterialId,
    leaf: MaterialId,
) {
    apply_and_invalidate(
        writer,
        frame,
        EditOp::box_(
            fixed_pt([x0, y0, 8]),
            fixed_pt([x1, y1, 16]),
            Mode::Fill(grass),
        ),
    );
    let y_span = (y1 - y0).max(16);
    let bar_a = [y0 + 4, (y0 + 12).min(y1)];
    let bar_b = [y0 + y_span / 2 + 4, (y0 + y_span / 2 + 12).min(y1)];
    for [by0, by1] in [bar_a, bar_b] {
        if by1 > by0 {
            apply_and_invalidate(
                writer,
                frame,
                EditOp::box_(
                    fixed_pt([x0, by0, 22]),
                    fixed_pt([x1, by1, 25]),
                    Mode::Fill(leaf),
                ),
            );
        }
    }
}

/// Carves all grass and foliage host voxels above the stone floor inside `[x0..x1, y0..y1]`.
fn clear_region(
    writer: &mut WorldWriter,
    frame: &mut Frame,
    [x0, x1]: [i32; 2],
    [y0, y1]: [i32; 2],
) {
    apply_and_invalidate(
        writer,
        frame,
        EditOp::box_(fixed_pt([x0, y0, 8]), fixed_pt([x1, y1, 28]), Mode::Carve),
    );
}

/// Audits exact slot conservation `live_slots + u32(free_top) == alloc_cursor`, `0` duplicate
/// non-empty `dir` slot indices, exact `dir_live == live_slots`, disjoint `free_stack` partition,
/// and `overflow_count == 0`.
fn assert_pool_conservation(frame: &Frame, step_label: &str) -> (u32, i32, u32) {
    let (stats, free_stack, dir) = subvoxel_pool_audit(frame);
    assert_eq!(
        stats.overflow_count, 0,
        "{step_label}: pool overflowed ({stats:?})"
    );
    assert!(
        stats.free_top >= 0 && (stats.free_top as u32) <= SUBVOXEL_FREE_STACK_LEN,
        "{step_label}: free_top {} out of 0..={SUBVOXEL_FREE_STACK_LEN} ({stats:?})",
        stats.free_top
    );
    let free_count = stats.free_top as u32;
    assert_eq!(
        stats.live_slots + free_count,
        stats.alloc_cursor,
        "{step_label}: slot conservation broken: live_slots ({}) + free_top ({free_count}) != alloc_cursor ({})",
        stats.live_slots,
        stats.alloc_cursor
    );
    assert!(
        stats.alloc_cursor <= stats.max_slots,
        "{step_label}: alloc_cursor {} > max_slots {}",
        stats.alloc_cursor,
        stats.max_slots
    );

    let mut owner_in_dir = vec![None::<usize>; stats.alloc_cursor as usize];
    let mut dir_live = 0u32;
    for (dir_idx, &entry) in dir.iter().enumerate() {
        if entry == 0 || entry == SUBVOXEL_DIR_EMPTY {
            continue;
        }
        let slot = entry - 1;
        assert!(
            slot < stats.alloc_cursor,
            "{step_label}: dir[{dir_idx}] references unallocated slot {slot} >= alloc_cursor {}",
            stats.alloc_cursor
        );
        if let Some(prev_idx) = owner_in_dir[slot as usize] {
            panic!(
                "{step_label}: duplicate slot {slot} owned by both dir[{prev_idx}] and dir[{dir_idx}]"
            );
        }
        owner_in_dir[slot as usize] = Some(dir_idx);
        dir_live += 1;
    }
    assert_eq!(
        dir_live, stats.live_slots,
        "{step_label}: directory live count ({dir_live}) != header live_slots ({})",
        stats.live_slots
    );

    let mut in_free_stack = vec![false; stats.alloc_cursor as usize];
    for (stack_pos, &slot) in free_stack[..free_count as usize].iter().enumerate() {
        assert!(
            slot < stats.alloc_cursor,
            "{step_label}: free_stack[{stack_pos}] holds slot {slot} >= alloc_cursor {}",
            stats.alloc_cursor
        );
        assert!(
            owner_in_dir[slot as usize].is_none(),
            "{step_label}: free_stack[{stack_pos}] slot {slot} is still live in dir[{:?}]",
            owner_in_dir[slot as usize]
        );
        assert!(
            !in_free_stack[slot as usize],
            "{step_label}: duplicate slot {slot} in free_stack at index {stack_pos}"
        );
        in_free_stack[slot as usize] = true;
    }
    for slot in 0..stats.alloc_cursor as usize {
        assert!(
            owner_in_dir[slot].is_some() ^ in_free_stack[slot],
            "{step_label}: slot {slot} neither live nor in free_stack"
        );
    }
    (stats.live_slots, stats.free_top, stats.alloc_cursor)
}

/// Plan 0218 Phase 1(a) & 1(b) (sharing one `Frame` to keep lavapipe gate runtime `< 10 s`):
/// - (b) seeding `free_top = -17` or `i32(SUBVOXEL_FREE_STACK_LEN) + 9` and running
///   `subvoxel_clamp` clamps `free_top` to `0` and `i32(SUBVOXEL_FREE_STACK_LEN)` to the unit;
/// - (a) 64 frames of simultaneous half-ring carving and half-ring grass/foliage planting hold
///   exact slot conservation `live_slots + u32(free_top) == alloc_cursor`, `0` duplicate
///   non-empty `dir` slot indices, and `overflow_count == 0` on every frame.
#[test]
fn subvoxel_clamp_bounds_and_concurrent_ring_churn_slot_conservation() {
    let Some((device, queue)) = device() else {
        return;
    };
    let (world, grass_mat, leaf_mat) = initial_churn_world();
    let (mut writer, _residency) = world.into_writer();
    let mut gpu = GpuWorld::with_config(
        &device,
        &queue,
        small(MirrorWindow::Fixed(writer.world().extent())),
    );
    sync_now(&mut gpu, writer.world()).expect("sync initial churn world");

    let mut frame = Frame::new(&device, &queue, W, H);
    frame.apply_settings(&subvoxel_settings());
    set_grass_ring_radius_m(&mut frame, 14.0);
    frame.set_grass_materials(&[grass_mat]);
    frame.set_foliage_materials(&[leaf_mat], &[], &[], &[leaf_mat]);
    frame.set_dt(1.0 / 60.0);

    // Part (b): verify `subvoxel_clamp` bounds `free_top` to `0..=i32(SUBVOXEL_FREE_STACK_LEN)`.
    let cap = SUBVOXEL_FREE_STACK_LEN as i32;
    assert_eq!(
        subvoxel_run_clamp(&frame, &gpu, -17),
        0,
        "free_top = -17 must clamp to 0"
    );
    assert_eq!(
        subvoxel_run_clamp(&frame, &gpu, cap + 9),
        cap,
        "free_top = SUBVOXEL_FREE_STACK_LEN + 9 must clamp to SUBVOXEL_FREE_STACK_LEN ({cap})"
    );
    for valid in [0, 1, 137, cap] {
        assert_eq!(
            subvoxel_run_clamp(&frame, &gpu, valid),
            valid,
            "in-range free_top = {valid} must stay unchanged"
        );
    }

    let base_cam = Camera {
        position: Vec3::new(X_MID as f32, Y_MID as f32, 30.0),
        yaw: 0.4,
        pitch: -0.5,
        vfov: 0.75,
    };
    let light = LightSettings::default();

    // Part (a), Frame 0: populate West half via initial full rebuild (zeroing header + directory).
    frame.render_once(&gpu, &base_cam, &light);
    let (live0, free0, cursor0) = assert_pool_conservation(&frame, "initial rebuild");
    assert!(
        live0 >= 24 && free0 == 0 && cursor0 == live0,
        "expected >= 24 initial live slots with free_top == 0, got live={live0} free={free0} cursor={cursor0}"
    );

    // 4-step cycle rotating the populated half around the ring (West -> East -> South -> North -> West)
    // across 64 incremental frames (`<= 4` edit boxes per frame so `edit_overflow` stays false).
    let mut max_free_top = 0i32;
    let mut total_replants = 0u64;
    for step in 0..64u32 {
        match step & 3 {
            // West populated -> clear West half, plant East half.
            0 => {
                clear_region(&mut writer, &mut frame, [X0, X_MID], [Y0, Y1]);
                plant_region(
                    &mut writer,
                    &mut frame,
                    [X_MID, X1],
                    [Y0, Y1],
                    grass_mat,
                    leaf_mat,
                );
            }
            // East populated -> clear North-East quadrant, plant South-West quadrant (= South half).
            1 => {
                clear_region(&mut writer, &mut frame, [X_MID, X1], [Y_MID, Y1]);
                plant_region(
                    &mut writer,
                    &mut frame,
                    [X0, X_MID],
                    [Y0, Y_MID],
                    grass_mat,
                    leaf_mat,
                );
            }
            // South populated -> clear South half, plant North half.
            2 => {
                clear_region(&mut writer, &mut frame, [X0, X1], [Y0, Y_MID]);
                plant_region(
                    &mut writer,
                    &mut frame,
                    [X0, X1],
                    [Y_MID, Y1],
                    grass_mat,
                    leaf_mat,
                );
            }
            // North populated -> clear North-East quadrant, plant South-West quadrant (= West half).
            _ => {
                clear_region(&mut writer, &mut frame, [X_MID, X1], [Y_MID, Y1]);
                plant_region(
                    &mut writer,
                    &mut frame,
                    [X0, X_MID],
                    [Y0, Y_MID],
                    grass_mat,
                    leaf_mat,
                );
            }
        }
        sync_now(&mut gpu, writer.world()).expect("sync churn step");

        // Nudge camera by 1 brick every 8 steps to exercise incremental ring + sphere shell deltas
        // simultaneously alongside edit-box clear/fill churn.
        let cam_shift = if (step / 8) & 1 == 1 { 8.0 } else { 0.0 };
        let cam = Camera {
            position: base_cam.position + Vec3::new(cam_shift, 0.0, 0.0),
            ..base_cam
        };
        frame.render_once(&gpu, &cam, &light);

        let (live, free_top, cursor) =
            assert_pool_conservation(&frame, &format!("churn frame {step}"));
        assert!(
            live >= 20,
            "churn frame {step}: expected populated half to retain >= 20 live slots, got {live}"
        );
        max_free_top = max_free_top.max(free_top);
        total_replants += u64::from(live);
        let _ = cursor;
    }

    let (_, _, final_cursor) = assert_pool_conservation(&frame, "post-64-frame churn");
    assert!(
        max_free_top > 0,
        "expected free_stack to hold reclaimed surplus slots during 64-frame churn"
    );
    assert!(
        u64::from(final_cursor) * 8 < total_replants,
        "expected reclaimed slots to be recycled across 64 frames (final_cursor={final_cursor}, cumulative_live={total_replants})"
    );
}
