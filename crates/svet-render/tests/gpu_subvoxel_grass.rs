//! GPU stillness and dig-clear gates for near-camera cosmetic sub-voxel meadow grass and
//! wildflowers (`ADR-0129`, `Plan 0127 Phase 6`).
//!
//! Runs on `SVET_REQUIRE_SOFTWARE_ADAPTER=1` lavapipe in `< 8 s`:
//! 1. With `wind.strength == 0.0` (`Wind::STILL`) and `UpscalerChoice::Off`, 16 consecutive
//!    frames produce `0` changed pixels (`ADR-0076` rule 1) while rendering live sub-voxel
//!    grass and wildflower tufts within the fixed `<= 26 MiB` VRAM reservation (`overflow == 0`).
//! 2. Carving a `GRASS` floor brick removes all sub-voxels above that carved floor brick
//!    immediately on the dig frame (zero floating grass blades over carved air), freeing its
//!    pool slot while neighboring uncarved grass bricks keep their tufts intact.

mod support;

use support::{device, small, sync_now};
use svet_render::debug::{
    hit_positions, hit_records, read_rgba8, read_rgba16u, read_rgba32f, subvoxel_reserved_bytes,
    subvoxel_stats,
};
use svet_render::exposure::Exposure;
use svet_render::glam::Vec3;
use svet_render::settings::{
    CloudQuality, Grass, Lighting, RenderScale, RenderSettings, ToneMap, UpscalerChoice,
    VolumetricQuality, Wind,
};
use svet_render::sky::{Body, Sky};
use svet_render::{Camera, Frame, GpuWorld, LightSettings, MirrorWindow};
use svet_world::{
    AIR, ChunkExtent, EditOp, FIXED_ONE, Fixed3, FnSource, Material, MaterialId, MaterialTable,
    Mode, World,
};

const W: u32 = 64;
const H: u32 = 48;
const HIT_SUBVOXEL_SHIFT: u16 = 12;
const HIT_SUBVOXEL_MASK: u16 = 15;
const MAX_RESERVED_BYTES: u64 = 26 * 1024 * 1024;

const CHUNK_X: i32 = 3;
const CHUNK_Y: i32 = 7;
const ORIGIN_X: i32 = CHUNK_X * 64;
const ORIGIN_Y: i32 = CHUNK_Y * 64;

fn grass_floor_world() -> (World, MaterialId) {
    let mut table = MaterialTable::new();
    let stone = table.push(Material {
        albedo: [0.42, 0.40, 0.38],
        ..Material::named("stone")
    });
    let grass = table.push(Material {
        albedo: [0.24, 0.44, 0.16],
        ..Material::named("grass")
    });
    let world = World::generate(
        ChunkExtent::new([CHUNK_X, CHUNK_Y, 0], [CHUNK_X + 1, CHUNK_Y + 1, 1]),
        &FnSource(move |[_, _, z]: [i32; 3]| {
            if z < 8 {
                stone
            } else if z < 16 {
                grass
            } else {
                AIR
            }
        }),
        &table,
    );
    (world, grass)
}

fn sunlit_sky() -> Sky {
    let sun_dir = Vec3::new(0.45, 0.30, 0.84).normalize().to_array();
    let moon_dir = sun_dir.map(|c| -c);
    Sky::new(Body::sun(sun_dir), Body::moon(moon_dir))
}

fn meadow_settings(grass: Grass, wind: Wind) -> RenderSettings {
    RenderSettings {
        grass,
        wind,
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

/// Plan 0127 Phase 6 (`ADR-0129`, `ADR-0076` rule 1):
/// 1. `Grass::Off` reserves `0 B`; `Grass::On` + `Wind::STILL` (`strength == 0.0`) with
///    `UpscalerChoice::Off` renders live `2.5 cm` tufts inside `<= 26 MiB` (`overflow == 0`)
///    and produces `0` changed pixels across 16 consecutive frames.
/// 2. Carving the busiest grass floor brick down to stone clears all sub-voxel blades above it
///    immediately on the dig frame (zero floating blades, slot freed, neighbors intact).
#[test]
fn still_wind_zero_pixel_delta_and_immediate_dig_clear() {
    let Some((device, queue)) = device() else {
        return;
    };
    let (world, grass_mat) = grass_floor_world();
    let (mut writer, _residency) = world.into_writer();
    let mut gpu = GpuWorld::with_config(
        &device,
        &queue,
        small(MirrorWindow::Fixed(writer.world().extent())),
    );
    sync_now(&mut gpu, writer.world()).expect("sync grass floor world");

    // Frame strictly inside chunk `(3, 7, 0)`'s interior (where `tuft_density` sits on a dense
    // meadow drift) so every ray hits live tufts while staying clear of the 1-chunk border cliff.
    let cam = Camera {
        position: Vec3::new((ORIGIN_X + 32) as f32, (ORIGIN_Y + 14) as f32, 26.0),
        yaw: std::f32::consts::FRAC_PI_2,
        pitch: -0.58,
        vfov: 0.72,
    };
    let light = LightSettings::default();

    let mut frame = Frame::new(&device, &queue, W, H);
    frame.apply_settings(&meadow_settings(Grass::Off, Wind::STILL));
    frame.set_grass_materials(&[grass_mat]);
    frame.set_sky(Some(sunlit_sky()));
    frame.set_dt(1.0 / 60.0);

    // Baseline without grass (`0 B` pool reservation).
    frame.render_once(&gpu, &cam, &light);
    assert_eq!(
        subvoxel_reserved_bytes(&frame),
        0,
        "Grass::Off must reserve 0 B of sub-voxel VRAM"
    );
    let img_off = read_rgba8(&device, &queue, frame.target());

    // Switch to `Grass::On` + `Wind::STILL` and verify 16 consecutive frames change 0 pixels.
    frame.apply_settings(&meadow_settings(Grass::On, Wind::STILL));
    frame.reset_history();
    frame.render_once(&gpu, &cam, &light);

    let stats_before = subvoxel_stats(&frame);
    assert!(
        stats_before.reserved_bytes > 0 && stats_before.reserved_bytes <= MAX_RESERVED_BYTES,
        "sub-voxel reservation {} B must be in (0, {MAX_RESERVED_BYTES}]",
        stats_before.reserved_bytes
    );
    assert!(
        stats_before.live_slots > 0 && stats_before.overflow_count == 0,
        "expected live sub-voxel slots with zero overflow, got {stats_before:?}"
    );

    let count_by_brick = |frame: &Frame| -> [[usize; 8]; 8] {
        let rec = read_rgba16u(&device, &queue, hit_records(frame));
        let pos = read_rgba32f(&device, &queue, hit_positions(frame));
        let mut counts = [[0usize; 8]; 8];
        for (r, p) in rec.iter().zip(pos.iter()) {
            let is_sv = (r[3] & 1) != 0 && ((r[3] >> HIT_SUBVOXEL_SHIFT) & HIT_SUBVOXEL_MASK) != 0;
            if is_sv && p[2] >= 16.0 && p[2] < 24.0 {
                let bx = ((p[0].floor() as i32) - ORIGIN_X) >> 3;
                let by = ((p[1].floor() as i32) - ORIGIN_Y) >> 3;
                if (0..8).contains(&bx) && (0..8).contains(&by) {
                    counts[bx as usize][by as usize] += 1;
                }
            }
        }
        counts
    };

    let counts_before = count_by_brick(&frame);
    let mut target_brick = (0usize, 0usize);
    let mut over_before = 0usize;
    let mut total_before = 0usize;
    for (bx, row) in counts_before.iter().enumerate() {
        for (by, &n) in row.iter().enumerate() {
            total_before += n;
            if n > over_before {
                over_before = n;
                target_brick = (bx, by);
            }
        }
    }
    let outside_before = total_before - over_before;
    assert!(
        over_before > 15 && outside_before > 15,
        "expected dense sub-voxel hits in target ({over_before}) and neighbor ({outside_before}) bricks"
    );

    let img0 = read_rgba8(&device, &queue, frame.target());
    let diff_vs_off = img0
        .chunks_exact(4)
        .zip(img_off.chunks_exact(4))
        .filter(|(a, b)| a != b)
        .count();
    assert!(
        diff_vs_off > 30,
        "Grass::On must visibly differ from Grass::Off ({diff_vs_off} pixels)"
    );

    for f in 1..16u32 {
        frame.render_once(&gpu, &cam, &light);
        let img = read_rgba8(&device, &queue, frame.target());
        let changed = img
            .chunks_exact(4)
            .zip(img0.chunks_exact(4))
            .filter(|(a, b)| a != b)
            .count();
        assert_eq!(
            changed, 0,
            "wind = 0 with FSR 2 off changed {changed} pixels on frame {f} (must be 0)"
        );
    }

    // Carve the busiest grass floor brick down to the stone layer beneath it.
    let bx0 = ORIGIN_X + (target_brick.0 * 8) as i32;
    let by0 = ORIGIN_Y + (target_brick.1 * 8) as i32;
    let dig_min = Fixed3([bx0, by0, 8].map(|v| i64::from(v) * FIXED_ONE));
    let dig_max = Fixed3([bx0 + 8, by0 + 8, 16].map(|v| i64::from(v) * FIXED_ONE));
    let res = writer
        .apply(&EditOp::box_(dig_min, dig_max, Mode::Carve))
        .expect("carve grass floor brick");
    let (aabb_min, aabb_max) = res.aabb.expect("carve returned non-empty AABB");
    sync_now(&mut gpu, writer.world()).expect("sync carved grass world");
    frame.invalidate(aabb_min.0, aabb_max.0);

    // Render ONE frame — the dig frame itself — and verify zero floating blades remain above
    // the carved floor brick, its pool slot was reclaimed, and surrounding bricks stay intact.
    frame.render_once(&gpu, &cam, &light);
    let stats_after = subvoxel_stats(&frame);
    let counts_after = count_by_brick(&frame);
    let over_after = counts_after[target_brick.0][target_brick.1];
    let total_after: usize = counts_after.iter().flatten().sum();
    let outside_after = total_after - over_after;

    assert_eq!(
        over_after, 0,
        "carving grass floor brick {target_brick:?} left {over_after} floating sub-voxel blade hits on the dig frame"
    );
    assert!(
        outside_after > 15,
        "neighboring uncarved grass bricks must retain tufts on the dig frame (got {outside_after})"
    );
    assert!(
        stats_after.live_slots < stats_before.live_slots,
        "expected carved air brick's slot to be freed on the dig frame (before={}, after={})",
        stats_before.live_slots,
        stats_after.live_slots
    );
    assert_eq!(stats_after.overflow_count, 0);
}
