//! Far-field `switch_t[0]` water continuity regression tests (Plan 0166): steep-walled deep
//! alpine valley lake (oblique and top-down nadir) and open-horizon deep ocean drop-off.

use std::sync::Arc;

use svet_render::debug::{liquid_rec, read_buffer, read_rgba8};
use svet_render::test_support::{FrameOnce, FrameSetters};
use svet_render::{
    BakeSettings, Camera, Frame, GpuWorld, GpuWorldConfig, LightSettings, MirrorWindow,
    exposure::Exposure,
    glam::Vec3,
    settings::{Lighting, ToneMap},
    sky::{Body, Sky},
    wgpu,
};
use svet_world::layout::{Brick, Chunk, brick_of_slot};
use svet_world::lod::{ClipChunk, ClipCoord};
use svet_world::*;

use super::{device, linear_frame};

fn read_all_liquid_recs(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &Frame,
    count: usize,
) -> Vec<[u32; 4]> {
    let buf = liquid_rec(frame).expect("liquid_rec");
    let bytes = read_buffer(device, queue, buf, 0, (count as u64) * 16);
    bytes
        .chunks_exact(16)
        .map(|c| {
            [
                u32::from_le_bytes(c[0..4].try_into().unwrap()),
                u32::from_le_bytes(c[4..8].try_into().unwrap()),
                u32::from_le_bytes(c[8..12].try_into().unwrap()),
                u32::from_le_bytes(c[12..16].try_into().unwrap()),
            ]
        })
        .collect()
}

/// Checks adjacent-pixel linear RGB and luminance continuity across the `!far_water` <->
/// `far_water` boundary at `switch_t[0]`.
fn assert_switch_t0_water_continuity(
    label: &str,
    w: usize,
    h: usize,
    rgba: &[u8],
    recs: &[[u32; 4]],
    require_near_floor: bool,
    max_step: f32,
) -> ([f64; 3], [f64; 3]) {
    const LIQ_PRESENT: u32 = 65536;
    const LIQ_FAR_WATER: u32 = 524288;
    const LIQ_FLOOR_FOUND: u32 = 1048576;

    let lin = |idx: usize| -> [f32; 3] {
        std::array::from_fn(|c| (f32::from(rgba[idx * 4 + c]) / 255.0).powf(2.2))
    };
    let luma = |rgb: [f32; 3]| -> f32 { 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2] };

    let mut near_n = 0usize;
    let mut near_floored_n = 0usize;
    let mut far_n = 0usize;
    let mut near_sum = [0.0f64; 3];
    let mut far_sum = [0.0f64; 3];
    for (idx, rec) in recs.iter().enumerate().take(w * h) {
        if (rec[3] & LIQ_PRESENT) == 0 {
            continue;
        }
        let rgb = lin(idx);
        if (rec[3] & LIQ_FAR_WATER) == 0 {
            near_n += 1;
            if (rec[3] & LIQ_FLOOR_FOUND) != 0 {
                near_floored_n += 1;
            }
            for c in 0..3 {
                near_sum[c] += f64::from(rgb[c]);
            }
        } else {
            far_n += 1;
            for c in 0..3 {
                far_sum[c] += f64::from(rgb[c]);
            }
        }
    }
    assert!(
        near_n >= 48 && far_n >= 48,
        "{label}: expected >= 48 near ({near_n}) and far ({far_n}) water pixels"
    );
    if require_near_floor {
        assert!(
            near_floored_n >= 48,
            "{label}: expected >= 48 near pixels with floor_found == true, got {near_floored_n}/{near_n}"
        );
    }

    let mut pairs = 0usize;
    let mut max_rgb = 0.0f32;
    let mut max_luma = 0.0f32;
    let mut worst_near = [0.0f32; 3];
    let mut worst_far = [0.0f32; 3];
    for y in 0..h {
        for x in 0..w {
            let a = y * w + x;
            let fa = recs[a][3];
            if (fa & LIQ_PRESENT) == 0 {
                continue;
            }
            let a_far = (fa & LIQ_FAR_WATER) != 0;
            for (nx, ny) in [(x + 1, y), (x, y + 1)] {
                if nx >= w || ny >= h {
                    continue;
                }
                let b = ny * w + nx;
                let fb = recs[b][3];
                if (fb & LIQ_PRESENT) == 0 {
                    continue;
                }
                let b_far = (fb & LIQ_FAR_WATER) != 0;
                if a_far == b_far {
                    continue;
                }
                let ca = lin(a);
                let cb = lin(b);
                pairs += 1;
                let pair_rgb = (0..3).fold(0.0f32, |m, c| m.max((ca[c] - cb[c]).abs()));
                if pair_rgb > max_rgb {
                    max_rgb = pair_rgb;
                    if a_far {
                        worst_far = ca;
                        worst_near = cb;
                    } else {
                        worst_near = ca;
                        worst_far = cb;
                    }
                }
                max_luma = max_luma.max((luma(ca) - luma(cb)).abs());
            }
        }
    }
    let near_mean = near_sum.map(|s| s / near_n as f64);
    let far_mean = far_sum.map(|s| s / far_n as f64);
    println!(
        "{label}: near={near_n} (floored={near_floored_n}) mean={near_mean:.4?}, \
         far={far_n} mean={far_mean:.4?}, pairs={pairs}, max_rgb={max_rgb:.4} (near={worst_near:.4?} far={worst_far:.4?}), max_luma={max_luma:.4}"
    );
    assert!(
        pairs >= 16,
        "{label}: expected >= 16 boundary pairs across switch_t[0], got {pairs}"
    );
    assert!(
        max_rgb <= max_step && max_luma <= max_step,
        "{label}: seam across switch_t[0] exceeded {max_step}: max_rgb={max_rgb:.4}, max_luma={max_luma:.4}"
    );
    (near_mean, far_mean)
}

fn alpine_valley_lake_world(near_extent: ChunkExtent) -> World {
    alpine_valley_lake_world_with_ior(near_extent, 1.333)
}

fn alpine_valley_lake_world_with_ior(near_extent: ChunkExtent, ior: f32) -> World {
    let mut table = MaterialTable::new();
    let rock = table.push(Material {
        albedo: [0.16, 0.15, 0.14],
        ..Material::named("alpine_rock")
    });
    let gravel = table.push(Material {
        albedo: [0.33, 0.29, 0.24],
        ..Material::named("gravel")
    });
    let water = table.push(Material {
        albedo: [0.05, 0.14, 0.19],
        ..Material::liquid(
            "glacial_water",
            LiquidOptics {
                absorption_m: [0.36, 0.13, 0.08],
                scattering_m: 0.025,
                ior,
                wave_scale: 0.0,
            },
        )
    });

    // 35 m deep lake (`z = 50..400`, surface at `z = 400.0`). Near window holds both the
    // lakebed (`z = 50`) and the nadir camera (`z = 541`) so `floor_found == true` inside
    // `switch_t[0]`.
    let world = World::generate(
        near_extent,
        &FnSource(move |v: [i32; 3]| {
            if v[2] < 50 {
                gravel
            } else if v[2] < 400 {
                water
            } else {
                AIR
            }
        }),
        &table,
    )
    .with_voxel_size(0.10);

    // Level-1 clip chunks (`cell_edge = 2`, 128^3 vox/chunk): bed at `z < 50` (cell < 25),
    // water `50..400` (`cz = 0..3`, top cell < 8 in `cz = 3`), air above.
    let mut l1_bed = Chunk::uniform(water);
    for slot in 0..512 {
        let b = brick_of_slot(slot);
        let cz0 = b[2] * 8;
        if cz0 + 8 <= 25 {
            l1_bed.set_brick(slot, Brick::Uniform(gravel));
        } else if cz0 < 25 {
            l1_bed.set_brick(
                slot,
                Brick::from_fn(|l| if cz0 + l[2] < 25 { gravel } else { water }),
            );
        }
    }
    let mut l1_top = Chunk::uniform(AIR);
    for slot in 0..512 {
        let b = brick_of_slot(slot);
        if b[2] == 0 {
            l1_top.set_brick(slot, Brick::Uniform(water));
        }
    }
    let l1_bed_clip = Arc::new(ClipChunk::Cells(Box::new(l1_bed)));
    let l1_water_clip = Arc::new(ClipChunk::Uniform(water));
    let l1_top_clip = Arc::new(ClipChunk::Cells(Box::new(l1_top)));
    let air_clip = Arc::new(ClipChunk::Uniform(AIR));
    let rock_clip = Arc::new(ClipChunk::Uniform(rock));
    for cz in 0..=4 {
        for cy in -3..=3 {
            for cx in -3..=4 {
                let c = match cz {
                    0 => Arc::clone(&l1_bed_clip),
                    1 | 2 => Arc::clone(&l1_water_clip),
                    3 => Arc::clone(&l1_top_clip),
                    _ => Arc::clone(&air_clip),
                };
                world.insert_clip(ClipCoord::new(1, [cx, cy, cz]), c);
            }
        }
    }
    // Level-3 clip chunks (`cell_edge = 8`, 512^3 vox/chunk): populate `cz = 0..=1` across the
    // lake footprint so `far_haze_walk` never flags resident level-1 lake hits as absent haze,
    // and place `400 m+` alpine valley walls (`cz = 8` -> top at `z = 4608`, `420 m` above the
    // lake) along `|cy| >= 2` (`|y| >= 1024` voxels) to darken `liquid_surface_sky_vis`.
    for cz in 0..=1 {
        for cy in -3..=3 {
            for cx in -3..=3 {
                world.insert_clip(ClipCoord::new(3, [cx, cy, cz]), Arc::clone(&air_clip));
            }
        }
    }
    for cy in [-3, -2, 2, 3] {
        for cx in -3..=3 {
            world.insert_clip(ClipCoord::new(3, [cx, cy, 8]), Arc::clone(&rock_clip));
        }
    }
    world
}

/// Plan 0166: a steep-walled deep alpine valley lake (`35 m` deep, `400 m` valley walls)
/// straddling `switch_t[0]` must have zero circular border (`<= 0.015` linear RGB / luma step)
/// in both oblique and top-down nadir (`h = 0.88 * switch_t[0]`) views.
#[test]
fn steep_alpine_valley_lake_has_zero_seam_across_switch_t0_oblique_and_nadir() {
    let Some((device, queue)) = device() else {
        return;
    };
    let near_extent = ChunkExtent::new([-2, -2, 0], [8, 2, 9]);
    let world = alpine_valley_lake_world(near_extent);

    let switch_t = [160.0_f32, 640.0, 1600.0, f32::MAX, f32::MAX, 4000.0];
    let mut cfg = GpuWorldConfig::new(MirrorWindow::Fixed(near_extent));
    cfg.clip_window = 18;
    cfg.clip_records = 512;
    cfg.clip_quads = 65_536;
    let mut gpu = GpuWorld::with_config(&device, &queue, cfg);
    gpu.set_focus(VoxelCoord([0, 0, 400]));
    gpu.set_far(3, switch_t);
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    gpu.sync(&world, &mut enc).expect("sync");
    queue.submit([enc.finish()]);

    let (w, h) = (48u32, 48u32);
    let mut frame = linear_frame(&device, &queue, w, h);
    let sky = Sky::new(Body::sun([-0.6, 0.1, 0.793]), Body::moon([0.0, 0.0, -1.0]));
    frame.set_sky(Some(sky));
    frame.set_lighting(Lighting {
        lamp: false,
        filter: false,
        tone_map: ToneMap::Identity,
        exposure: Exposure::Manual(0.004),
        ..Lighting::default()
    });
    frame.set_far_field(true, switch_t);
    svet_render::debug::set_far_seam(&mut frame, 0.0, 0.0);

    // Bake the lakebed layer (`z = 0` chunks) so near water exercises baked sky attenuation.
    let bake_cfg = BakeSettings {
        brick_samples: 4,
        ..BakeSettings::default()
    };
    frame
        .light_mut()
        .bake_until(
            &mut gpu,
            &world,
            ChunkExtent::new([-2, -2, 0], [8, 2, 1]),
            &bake_cfg,
            &mut |_| {},
        )
        .expect("bake lakebed");

    // 1. Oblique view across the deep alpine lake straddling `switch_t[0]`.
    let oblique_cam = Camera {
        position: Vec3::new(-64.0, 0.5, 448.0),
        yaw: 0.0,
        pitch: -24.0_f32.to_radians(),
        vfov: 28.0_f32.to_radians(),
    };
    frame.render(&gpu, &oblique_cam, &LightSettings::at_eye());
    let oblique_rgba = read_rgba8(&device, &queue, frame.target());
    let oblique_recs = read_all_liquid_recs(&device, &queue, &frame, (w * h) as usize);
    assert_switch_t0_water_continuity(
        "alpine valley oblique",
        w as usize,
        h as usize,
        &oblique_rgba,
        &oblique_recs,
        true,
        0.015,
    );

    // 2. Top-down nadir view at `h = 0.88 * switch_t[0]` straddling the `switch_t[0]` cone.
    let nadir_cam = Camera {
        position: Vec3::new(0.5, 0.5, 400.0 + 0.88 * switch_t[0]),
        yaw: 0.0,
        pitch: -89.9_f32.to_radians(),
        vfov: 60.0_f32.to_radians(),
    };
    frame.render(&gpu, &nadir_cam, &LightSettings::at_eye());
    let nadir_rgba = read_rgba8(&device, &queue, frame.target());
    let nadir_recs = read_all_liquid_recs(&device, &queue, &frame, (w * h) as usize);
    let (_near_mean, far_mean) = assert_switch_t0_water_continuity(
        "alpine valley nadir",
        w as usize,
        h as usize,
        &nadir_rgba,
        &nadir_recs,
        true,
        0.015,
    );
    assert!(
        far_mean[2] > far_mean[1] && far_mean[2] > 0.005,
        "deep alpine water must retain natural upper-column blue scatter (not pitch black): {far_mean:.4?}"
    );
}

/// Plan 0166: an open-horizon deep ocean drop-off (`25 m` deep, zero mountains, `sky_vis == 1.0`,
/// `floor_found == true` on the near side vs `far_water` on the far side) must be seamless
/// (`<= 0.015` linear RGB / luma step) across `switch_t[0]`.
#[test]
fn open_ocean_dropoff_has_zero_seam_across_switch_t0() {
    let Some((device, queue)) = device() else {
        return;
    };
    let mut table = MaterialTable::new();
    let sand = table.push(Material {
        albedo: [0.75, 0.78, 0.80],
        ..Material::named("coral_sand")
    });
    let water = table.push(Material {
        albedo: [0.06, 0.42, 0.58],
        ..Material::liquid(
            "ocean_water",
            LiquidOptics {
                absorption_m: [0.45, 0.06, 0.02],
                scattering_m: 0.04,
                ior: 1.333,
                wave_scale: 0.0,
            },
        )
    });

    // 25 m deep ocean (`z = 50..300`, surface at `z = 300.0`, flat open horizon).
    let near_extent = ChunkExtent::new([-2, -3, 0], [6, 3, 6]);
    let world = World::generate(
        near_extent,
        &FnSource(move |v: [i32; 3]| {
            if v[2] < 50 {
                sand
            } else if v[2] < 300 {
                water
            } else {
                AIR
            }
        }),
        &table,
    )
    .with_voxel_size(0.10);

    // Level-1 clip chunks (`cell_edge = 2`, 128^3 vox/chunk): sand `z < 50` (cell < 25 in `cz=0`),
    // water `50..300` (`cz = 0..2`, cell < 22 in `cz = 2`), air above.
    let mut l1_bed = Chunk::uniform(water);
    for slot in 0..512 {
        let b = brick_of_slot(slot);
        let cz0 = b[2] * 8;
        if cz0 + 8 <= 25 {
            l1_bed.set_brick(slot, Brick::Uniform(sand));
        } else if cz0 < 25 {
            l1_bed.set_brick(
                slot,
                Brick::from_fn(|l| if cz0 + l[2] < 25 { sand } else { water }),
            );
        }
    }
    let mut l1_top = Chunk::uniform(AIR);
    for slot in 0..512 {
        let b = brick_of_slot(slot);
        let cz0 = b[2] * 8;
        if cz0 + 8 <= 22 {
            l1_top.set_brick(slot, Brick::Uniform(water));
        } else if cz0 < 22 {
            l1_top.set_brick(
                slot,
                Brick::from_fn(|l| if cz0 + l[2] < 22 { water } else { AIR }),
            );
        }
    }
    let l1_bed_clip = Arc::new(ClipChunk::Cells(Box::new(l1_bed)));
    let l1_water_clip = Arc::new(ClipChunk::Uniform(water));
    let l1_top_clip = Arc::new(ClipChunk::Cells(Box::new(l1_top)));
    let air_clip = Arc::new(ClipChunk::Uniform(AIR));
    for cz in 0..=3 {
        for cy in -3..=3 {
            for cx in -3..=4 {
                let c = match cz {
                    0 => Arc::clone(&l1_bed_clip),
                    1 => Arc::clone(&l1_water_clip),
                    2 => Arc::clone(&l1_top_clip),
                    _ => Arc::clone(&air_clip),
                };
                world.insert_clip(ClipCoord::new(1, [cx, cy, cz]), c);
            }
        }
    }

    let switch_t = [160.0_f32, 640.0, 1280.0, f32::MAX, f32::MAX, 2560.0];
    let mut cfg = GpuWorldConfig::new(MirrorWindow::Fixed(near_extent));
    cfg.clip_window = 10;
    cfg.clip_records = 256;
    cfg.clip_quads = 32_768;
    let mut gpu = GpuWorld::with_config(&device, &queue, cfg);
    gpu.set_focus(VoxelCoord([0, 0, 300]));
    gpu.set_far(1, switch_t);
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    gpu.sync(&world, &mut enc).expect("sync");
    queue.submit([enc.finish()]);

    let (w, h) = (48u32, 48u32);
    let mut frame = linear_frame(&device, &queue, w, h);
    let sky = Sky::new(Body::sun([-0.4, 0.0, 0.9165]), Body::moon([0.0, 0.0, -1.0]));
    frame.set_sky(Some(sky));
    frame.set_lighting(Lighting {
        lamp: false,
        filter: false,
        tone_map: ToneMap::Identity,
        exposure: Exposure::Manual(0.002),
        ..Lighting::default()
    });
    frame.set_far_field(true, switch_t);
    svet_render::debug::set_far_seam(&mut frame, 0.0, 0.0);

    // Bake the ocean floor so near water exercises baked sky attenuation + 3D sun shadow.
    let bake_cfg = BakeSettings {
        brick_samples: 4,
        ..BakeSettings::default()
    };
    frame
        .light_mut()
        .bake_until(
            &mut gpu,
            &world,
            ChunkExtent::new([-2, -3, 0], [6, 3, 1]),
            &bake_cfg,
            &mut |_| {},
        )
        .expect("bake ocean floor");

    let cam = Camera {
        position: Vec3::new(-64.0, 0.5, 348.0),
        yaw: 0.0,
        pitch: -24.0_f32.to_radians(),
        vfov: 28.0_f32.to_radians(),
    };
    frame.render(&gpu, &cam, &LightSettings::at_eye());
    let rgba = read_rgba8(&device, &queue, frame.target());
    let recs = read_all_liquid_recs(&device, &queue, &frame, (w * h) as usize);
    let (_near_mean, far_mean) = assert_switch_t0_water_continuity(
        "open ocean 25m drop-off",
        w as usize,
        h as usize,
        &rgba,
        &recs,
        true,
        0.015,
    );
    assert!(
        far_mean[2] > far_mean[1] && far_mean[1] > far_mean[0] && far_mean[2] > 0.015,
        "deep open ocean must stay rich blue (B > G > R, not near-black): {far_mean:.4?}"
    );
}

struct FiveLevelWaterCase {
    name: &'static str,
    voxel_size: f32,
    water_top_z: i32,
    bed_top_z: i32,
    /// Matches `NotreDameSource`'s `SiteColumn::coarse_at` (`zh <= ground_z`) vs
    /// `MountainSource`'s center sample (`tz < bed_z`).
    bed_below_cell_top: bool,
    bed_albedo: [f32; 3],
    water_albedo: [f32; 3],
    absorption_m: [f32; 3],
    scattering_m: f32,
}

fn build_five_level_water_world(c: &FiveLevelWaterCase) -> World {
    let mut table = MaterialTable::new();
    let bed = table.push(Material {
        albedo: c.bed_albedo,
        ..Material::named("bed")
    });
    let water = table.push(Material {
        albedo: c.water_albedo,
        ..Material::liquid(
            "water",
            LiquidOptics {
                absorption_m: c.absorption_m,
                scattering_m: c.scattering_m,
                ior: 1.333,
                wave_scale: 0.0,
            },
        )
    });
    let (water_z, bed_z) = (c.water_top_z, c.bed_top_z);
    let cz0 = (bed_z - 32).div_euclid(64);
    let cz1 = (water_z + 64).div_euclid(64) + 1;
    let world = World::generate(
        ChunkExtent::new([-1, -1, cz0], [2, 1, cz1]),
        &FnSource(move |v: [i32; 3]| {
            if v[2] < bed_z {
                bed
            } else if v[2] < water_z {
                water
            } else {
                AIR
            }
        }),
        &table,
    )
    .with_voxel_size(c.voxel_size);

    for level in 1..=svet_world::lod::CLIP_LEVELS {
        let e = 1i32 << level;
        let span = 64 * e;
        let lz0 = (bed_z - span).div_euclid(span);
        let lz1 = (water_z + 720).div_euclid(span) + 1;
        let half = e / 2 - 1;
        let cx_max = match level {
            1 => 6,
            2 => 4,
            3 => 3,
            _ => 2,
        };
        for cz in lz0..lz1 {
            let z0 = cz * span;
            let z1 = z0 + span;
            let proto = if z0 >= water_z {
                Arc::new(ClipChunk::Uniform(AIR))
            } else if z1 <= bed_z {
                Arc::new(ClipChunk::Uniform(bed))
            } else if z0 >= bed_z && z1 <= water_z {
                Arc::new(ClipChunk::Uniform(water))
            } else {
                let mut ch = Chunk::uniform(AIR);
                for bz in 0..8 {
                    let mut layer = [AIR; 8];
                    for dz in 0..8 {
                        let zl = z0 + (bz * 8 + dz) * e;
                        let tz = zl + half;
                        let is_bed = if c.bed_below_cell_top {
                            zl + e <= bed_z
                        } else {
                            tz < bed_z
                        };
                        layer[dz as usize] = if is_bed {
                            bed
                        } else if tz < water_z {
                            water
                        } else {
                            AIR
                        };
                    }
                    let brick = if layer.iter().all(|&m| m == layer[0]) {
                        Brick::Uniform(layer[0])
                    } else {
                        Brick::from_fn(|[_, _, dz]| layer[dz as usize])
                    };
                    for by in 0..8 {
                        for bx in 0..8 {
                            ch.set_brick(
                                svet_world::layout::brick_slot([bx, by, bz]),
                                brick.clone(),
                            );
                        }
                    }
                }
                Arc::new(ClipChunk::Cells(Box::new(ch)))
            };
            for cy in -2..2 {
                for cx in -1..cx_max {
                    world.insert_clip(ClipCoord::new(level, [cx, cy, cz]), Arc::clone(&proto));
                }
            }
        }
    }
    world
}

fn assert_five_level_far_water_joins(
    label: &str,
    w: usize,
    h: usize,
    rgba: &[u8],
    recs: &[[u32; 4]],
    info: &[[u16; 4]],
) {
    const LIQ_PRESENT: u32 = 65536;
    const LIQ_FAR_WATER: u32 = 524288;
    let lin = |idx: usize| -> [f32; 3] {
        std::array::from_fn(|ch| (f32::from(rgba[idx * 4 + ch]) / 255.0).powf(2.2))
    };
    let luma = |rgb: [f32; 3]| -> f32 { 0.2126 * rgb[0] + 0.7152 * rgb[1] + 0.0722 * rgb[2] };

    let mut far_by_level = [0usize; 6];
    let mut join_pairs = [0usize; 4];
    let mut join_max_rgb = [0.0f32; 4];
    let mut join_max_luma = [0.0f32; 4];
    let (mut max_rgb, mut max_luma) = (0.0f32, 0.0f32);
    let mut worst_info = String::new();
    for y in 0..h {
        for x in 0..w {
            let a = y * w + x;
            if (recs[a][3] & (LIQ_PRESENT | LIQ_FAR_WATER)) != (LIQ_PRESENT | LIQ_FAR_WATER) {
                continue;
            }
            let la = usize::from((info[a][3] >> 7) & 7);
            if la < 6 {
                far_by_level[la] += 1;
            }
            for (nx, ny) in [(x + 1, y), (x, y + 1)] {
                if nx >= w || ny >= h {
                    continue;
                }
                let b = ny * w + nx;
                if (recs[b][3] & (LIQ_PRESENT | LIQ_FAR_WATER)) != (LIQ_PRESENT | LIQ_FAR_WATER) {
                    continue;
                }
                let lb = usize::from((info[b][3] >> 7) & 7);
                if la == lb || la == 0 || lb == 0 {
                    continue;
                }
                let (lo, hi) = (la.min(lb), la.max(lb));
                let (ca, cb) = (lin(a), lin(b));
                let mut prgb = 0.0f32;
                for ch in 0..3 {
                    prgb = prgb.max((ca[ch] - cb[ch]).abs());
                }
                let pluma = (luma(ca) - luma(cb)).abs();
                if hi == lo + 1 && (1..=4).contains(&lo) {
                    join_pairs[lo - 1] += 1;
                    join_max_rgb[lo - 1] = join_max_rgb[lo - 1].max(prgb);
                    join_max_luma[lo - 1] = join_max_luma[lo - 1].max(pluma);
                }
                if prgb > max_rgb {
                    worst_info = format!(
                        "worst ({x},{y}) L{la}->{nx},{ny} L{lb} ca={ca:.4?} cb={cb:.4?} t=({:.1},{:.1}) flags=({:#x},{:#x})",
                        f32::from_bits(recs[a][0]),
                        f32::from_bits(recs[b][0]),
                        info[a][3],
                        info[b][3],
                    );
                }
                max_rgb = max_rgb.max(prgb);
                max_luma = max_luma.max(pluma);
            }
        }
    }
    println!(
        "{label}: far_by_level={far_by_level:?}, join_pairs={join_pairs:?}, join_max_rgb={join_max_rgb:.4?}, join_max_luma={join_max_luma:.4?}, {worst_info}"
    );
    for lvl in 1..=5 {
        assert!(
            far_by_level[lvl] >= 20,
            "{label}: expected >= 20 LIQ_FAR_WATER pixels at L{lvl}, got {far_by_level:?}"
        );
    }
    for j in 0..4 {
        assert!(
            join_pairs[j] >= 8,
            "{label}: expected >= 8 L{}<->L{} boundary pairs, got {join_pairs:?}",
            j + 1,
            j + 2
        );
    }
    assert!(
        max_rgb <= 0.020 && max_luma <= 0.020,
        "{label}: L1..L5 LIQ_FAR_WATER step exceeded 0.020: max_rgb={max_rgb:.4}, max_luma={max_luma:.4}"
    );
}

/// Plan 0201 Phase 3: `LIQ_FAR_WATER` Beer-Lambert continuity across all 5 clip levels
/// (`L1..L5`, `switch_t[0..4]`) on both `mountains` (`10 cm`, glacial lake) and `notre-dame`
/// (`5 cm`, continuous Seine water at `SEINE_WATER_Z = -110` over `SEINE_BED_MIN_Z = -210`)
/// stays `<= 0.020` linear RGB and luma step across every adjacent ring boundary (`< 9 s` lavapipe).
#[test]
fn five_level_far_water_continuity_on_mountains_and_notre_dame() {
    let Some((device, queue)) = device() else {
        return;
    };
    let cases = [
        FiveLevelWaterCase {
            name: "mountains glacial lake",
            voxel_size: 0.10,
            water_top_z: 200,
            bed_top_z: 50,
            bed_below_cell_top: false,
            bed_albedo: [0.33, 0.29, 0.24],
            water_albedo: [0.05, 0.14, 0.19],
            absorption_m: [0.36, 0.13, 0.08],
            scattering_m: 0.025,
        },
        FiveLevelWaterCase {
            // Exact `apps/notre-dame` Seine optics: `#27524c` linear albedo `[0.020, 0.084, 0.072]`
            // modulated by `water_tint_corner` `DEEP = [48, 126, 118, 156]` (`clarity_scale = 1.388`
            // over `absorption_m = [0.50, 0.11, 0.08]`).
            name: "notre-dame Seine",
            voxel_size: 0.05,
            water_top_z: -110,
            bed_top_z: -210,
            bed_below_cell_top: true,
            bed_albedo: [0.50, 0.47, 0.40],
            water_albedo: [0.004, 0.042, 0.033],
            absorption_m: [0.694, 0.153, 0.111],
            scattering_m: 0.06,
        },
    ];
    let (w, h) = (72u32, 48u32);
    let mut frame = linear_frame(&device, &queue, w, h);
    let sky = Sky::new(Body::sun([-0.3, 0.4, 0.86]), Body::moon([0.0, 0.0, -1.0]));
    frame.set_sky(Some(sky));
    frame.set_lighting(Lighting {
        lamp: false,
        filter: false,
        tone_map: ToneMap::Identity,
        exposure: Exposure::Manual(0.002),
        ..Lighting::default()
    });
    let mut st = frame.settings();
    st.aerial = false;
    frame.apply_settings(&st);

    for c in &cases {
        let world = build_five_level_water_world(c);
        let eye_z = c.water_top_z as f32 + 640.5;
        let switch = [760.0, 940.0, 1180.0, 1520.0, 1950.0, 2900.0];
        let mut cfg = GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()));
        cfg.budget_bytes = 64 << 20;
        cfg.clip_window = 6;
        cfg.clip_records = 256;
        cfg.clip_quads = 1 << 16;
        let mut gpu = GpuWorld::with_config(&device, &queue, cfg);
        gpu.set_focus(VoxelCoord([0, 0, eye_z as i32]));
        gpu.set_far(5, switch);
        while svet_render::test_support::sync_now(&mut gpu, &world)
            .expect("sync")
            .pending_chunks
            > 0
            || svet_render::debug::far_stats(&gpu).is_some_and(|s| s.pending > 0)
        {}
        frame.set_far_field(true, switch);
        svet_render::debug::set_far_seam(&mut frame, 128.0, 128.0);
        frame.reset_history();
        let cam = Camera {
            position: Vec3::new(0.5, 0.5, eye_z),
            yaw: 0.0,
            pitch: -32.0_f32.to_radians(),
            vfov: 32.0_f32.to_radians(),
        };
        frame.render(&gpu, &cam, &LightSettings::at_eye());
        let rgba = read_rgba8(&device, &queue, frame.target());
        let recs = read_all_liquid_recs(&device, &queue, &frame, (w * h) as usize);
        let info = svet_render::debug::read_rgba16u(
            &device,
            &queue,
            svet_render::debug::hit_records(&frame),
        );
        assert_five_level_far_water_joins(c.name, w as usize, h as usize, &rgba, &recs, &info);
    }
}

/// Distant `L1` cliff reflection continuity across `switch_t[0]`: when a reflection ray from
/// near water (`!far_water`) exits resident near chunks into an absent gap before a distant
/// `L1` cliff, `liquid_trace_world_hit` hands off immediately at the absent boundary so near
/// and far water reflect the cliff identically (`<= 0.015` linear RGB / luma step).
#[test]
fn distant_l1_cliff_reflection_stays_seamless_across_switch_t0() {
    let Some((device, queue)) = device() else {
        return;
    };
    let near_extent = ChunkExtent::new([-2, -2, 0], [8, 2, 9]);
    let world = alpine_valley_lake_world(near_extent);
    let table = world.materials();
    let rock = table
        .rows()
        .iter()
        .position(|m| m.name == "alpine_rock")
        .expect("alpine_rock") as MaterialId;
    let rock_clip = Arc::new(ClipChunk::Uniform(rock));
    // Place a bright distant cliff wall along `+X` in `L1` (`cx = 4..=5`, `x = 512..768` voxels,
    // outside `near_extent`) directly across the lake so oblique reflection rays from both sides
    // of `switch_t[0]` must walk into `L1` to reflect it.
    for cz in 3..=6 {
        for cy in -3..=3 {
            for cx in 4..=5 {
                world.insert_clip(ClipCoord::new(1, [cx, cy, cz]), Arc::clone(&rock_clip));
            }
        }
    }

    let switch_t = [160.0_f32, 640.0, 1600.0, f32::MAX, f32::MAX, 4000.0];
    let mut cfg = GpuWorldConfig::new(MirrorWindow::Fixed(near_extent));
    cfg.clip_window = 18;
    cfg.clip_records = 512;
    cfg.clip_quads = 65_536;
    let mut gpu = GpuWorld::with_config(&device, &queue, cfg);
    gpu.set_focus(VoxelCoord([0, 0, 400]));
    gpu.set_far(3, switch_t);
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    gpu.sync(&world, &mut enc).expect("sync");
    queue.submit([enc.finish()]);

    let (w, h) = (36u32, 36u32);
    let mut frame = linear_frame(&device, &queue, w, h);
    let sky = Sky::new(Body::sun([-0.6, 0.1, 0.793]), Body::moon([0.0, 0.0, -1.0]));
    frame.set_sky(Some(sky));
    frame.set_lighting(Lighting {
        lamp: false,
        filter: false,
        tone_map: ToneMap::Identity,
        exposure: Exposure::Manual(0.004),
        ..Lighting::default()
    });
    frame.set_far_field(true, switch_t);
    svet_render::debug::set_far_seam(&mut frame, 0.0, 0.0);

    let oblique_cam = Camera {
        position: Vec3::new(-64.0, 0.5, 448.0),
        yaw: 0.0,
        pitch: -24.0_f32.to_radians(),
        vfov: 28.0_f32.to_radians(),
    };
    frame.render(&gpu, &oblique_cam, &LightSettings::at_eye());
    let oblique_rgba = read_rgba8(&device, &queue, frame.target());
    let oblique_recs = read_all_liquid_recs(&device, &queue, &frame, (w * h) as usize);
    assert_switch_t0_water_continuity(
        "distant L1 cliff oblique",
        w as usize,
        h as usize,
        &oblique_rgba,
        &oblique_recs,
        false,
        0.015,
    );

    // Also place the sun behind the tall `L3` valley wall (`cy = 2, cz = 8`, `z = 4096..4608`)
    // so both near and far water must take the same 3D hierarchical sun shadow across
    // `switch_t[0]` without a bright sunlit near disc.
    frame.set_sky(Some(Sky::new(
        Body::sun([0.0, 0.30, 0.954]),
        Body::moon([0.0, 0.0, -1.0]),
    )));
    frame.reset_history();
    frame.render(&gpu, &oblique_cam, &LightSettings::at_eye());
    let shadow_rgba = read_rgba8(&device, &queue, frame.target());
    let shadow_recs = read_all_liquid_recs(&device, &queue, &frame, (w * h) as usize);
    assert_switch_t0_water_continuity(
        "distant L3 valley shadow oblique",
        w as usize,
        h as usize,
        &shadow_rgba,
        &shadow_recs,
        false,
        0.015,
    );
}

/// Overcast cloud BSM continuity across `switch_t[0]`: near water (`!far_water`) must apply
/// `cloud_bsm_transmittance` identically to `far_water` so overcast / stormy skies never paint
/// a bright sunlit circular disc inside `switch_t[0]`.
#[test]
#[ignore = "soak"]
fn overcast_cloud_bsm_stays_seamless_across_switch_t0() {
    let Some((device, queue)) = device() else {
        return;
    };
    let near_extent = ChunkExtent::new([-2, -2, 0], [8, 2, 9]);
    // Set `ior = 1.0` (`F = 0`) so the test isolates water-body `cloud_bsm_transmittance`
    // continuity across `switch_t[0]` without per-pixel cumulus-edge variance in `cloud_sky_in`
    // now that `WaterReflection::Off` is retired (Plan 0207 Phase 1).
    let world = alpine_valley_lake_world_with_ior(near_extent, 1.0);

    let switch_t = [160.0_f32, 640.0, 1600.0, f32::MAX, f32::MAX, 4000.0];
    let mut cfg = GpuWorldConfig::new(MirrorWindow::Fixed(near_extent));
    cfg.clip_window = 18;
    cfg.clip_records = 512;
    cfg.clip_quads = 65_536;
    let mut gpu = GpuWorld::with_config(&device, &queue, cfg);
    gpu.set_focus(VoxelCoord([0, 0, 400]));
    gpu.set_far(3, switch_t);
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    gpu.sync(&world, &mut enc).expect("sync");
    queue.submit([enc.finish()]);

    let (w, h) = (32u32, 32u32);
    let mut frame = linear_frame(&device, &queue, w, h);
    let sky = Sky::new(Body::sun([-0.6, 0.1, 0.793]), Body::moon([0.0, 0.0, -1.0]));
    frame.set_sky(Some(sky));
    frame.set_lighting(Lighting {
        lamp: false,
        filter: false,
        tone_map: ToneMap::Identity,
        exposure: Exposure::Manual(0.004),
        ..Lighting::default()
    });
    let mut st = frame.settings();
    st.clouds = svet_render::CloudQuality::Medium;
    st.water_reflection = svet_render::settings::WaterReflection::Sky;
    frame.apply_settings(&st);
    frame.set_clouds(Some(svet_render::Clouds {
        coverage: 1.0,
        density: 0.08,
        cirrus_coverage: 0.0,
        ..svet_render::Clouds::default()
    }));
    frame.set_far_field(true, switch_t);
    svet_render::debug::set_far_seam(&mut frame, 0.0, 0.0);

    let oblique_cam = Camera {
        position: Vec3::new(-64.0, 0.5, 448.0),
        yaw: 0.0,
        pitch: -24.0_f32.to_radians(),
        vfov: 28.0_f32.to_radians(),
    };
    frame.render(&gpu, &oblique_cam, &LightSettings::at_eye());
    let oblique_rgba = read_rgba8(&device, &queue, frame.target());
    let oblique_recs = read_all_liquid_recs(&device, &queue, &frame, (w * h) as usize);
    assert_switch_t0_water_continuity(
        "overcast oblique",
        w as usize,
        h as usize,
        &oblique_rgba,
        &oblique_recs,
        false,
        0.015,
    );
}
