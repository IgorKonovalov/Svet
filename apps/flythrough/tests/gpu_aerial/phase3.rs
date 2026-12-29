//! Plan 0180 Phase 3 GPU assertions (soak on lavapipe): sunset wall mist bloom retirement
//! (`30 m` and `150 m`), `> 96 m` canyon cliff `2`-deg rotation stability, `20 m` valley-hollow
//! mist pooling, and drifting 3D indoor sunbeam dust wisps with zero closed-roof fog leak.

use crate::shadowed_shafts::{set_aerial, sync};
use flythrough::test_support as support;
use svet_render::exposure::Exposure;
use svet_render::settings::{Lighting, ToneMap};
use svet_render::sky::{Body, Sky};
use svet_render::test_support::FrameSetters;
use svet_render::{Camera, Frame, GpuWorld, LightSettings, glam::Vec3, wgpu};
use svet_world::layout::{Brick, CHUNK_BRICKS, Chunk, brick_of_slot};
use svet_world::{
    AIR, BRICK_EDGE, ChunkCoord, ChunkExtent, Material, MaterialId, MaterialTable, World,
    WorldSource,
};

/// Fast brick-level `WorldSource` (`512x` faster than debug `FnSource` per-voxel closures): maps
/// each `8^3` brick origin `[bx, by, bz]` in voxels directly to a `Brick::uniform(material)`.
struct BrickSource<F>(F);

impl<F: Fn([i32; 3]) -> MaterialId + Sync> WorldSource for BrickSource<F> {
    fn chunk(&self, coord: ChunkCoord, out: &mut Chunk) {
        let base = coord.min_voxel().0;
        for slot in 0..CHUNK_BRICKS {
            let b = brick_of_slot(slot);
            let origin = [
                base[0] + b[0] * BRICK_EDGE,
                base[1] + b[1] * BRICK_EDGE,
                base[2] + b[2] * BRICK_EDGE,
            ];
            let mat = (self.0)(origin);
            if mat != AIR {
                out.set_brick(slot, Brick::Uniform(mat));
            }
        }
    }
}

fn max_roi_diff(a: &[u8], b: &[u8], w: usize, ys: std::ops::Range<usize>) -> u8 {
    let mut m = 0u8;
    for y in ys {
        for x in 36..60 {
            let i = 4 * (y * w + x);
            for k in 0..3 {
                m = m.max(a[i + k].abs_diff(b[i + k]));
            }
        }
    }
    m
}

fn px_luma(img: &[u8], w: usize, x: usize, y: usize) -> f32 {
    let i = 4 * (y * w + x);
    0.2126 * img[i] as f32 + 0.7152 * img[i + 1] as f32 + 0.0722 * img[i + 2] as f32
}

fn px_linear_luma(img: &[u8], w: usize, x: usize, y: usize) -> f32 {
    let i = 4 * (y * w + x);
    let lin = |b: u8| (f32::from(b) / 255.0).powf(2.2);
    0.2126 * lin(img[i]) + 0.7152 * lin(img[i + 1]) + 0.0722 * lin(img[i + 2])
}

fn check_sunset_walls_30m_and_150m(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &mut Frame,
    table: &MaterialTable,
    stone: MaterialId,
) {
    let wall_world = World::generate(
        ChunkExtent::new([0, 0, 0], [2, 8, 2]),
        &BrickSource(move |p: [i32; 3]| {
            if p[2] < 16 || ((360..368).contains(&p[1]) && p[2] < 112) {
                stone
            } else {
                AIR
            }
        }),
        table,
    )
    .with_voxel_size(0.50);
    let gpu_wall = sync(device, queue, &wall_world);

    let el10 = 10f32.to_radians();
    let sun_y = [0.0, el10.cos(), el10.sin()];
    frame.set_lighting(Lighting {
        lamp: false,
        filter: true,
        exposure: Exposure::Manual(2e-4),
        tone_map: ToneMap::Aces,
        ..Lighting::default()
    });
    frame
        .light_mut()
        .set_light_hooks(svet_render::settings::LightHooks {
            key_no_jitter: true,
            ..Default::default()
        });
    frame.set_sky(Some(Sky {
        altitude_zero_z: 16.0,
        haze: 50.0,
        mist: svet_render::sky::Mist {
            density_per_km: 30.0,
            falloff_m: 8.0,
            base_m: -6.0,
            g: 0.6,
        },
        ..Sky::new(Body::sun(sun_y), Body::moon(sun_y.map(|c| -c)))
    }));

    for (label, eye_y) in [("30m", 300.0f32), ("150m", 60.0f32)] {
        let cam = Camera {
            position: Vec3::new(64.0, eye_y, 20.0),
            yaw: std::f32::consts::FRAC_PI_2,
            pitch: 0.0,
            vfov: 0.28,
        };
        frame.reset_history();
        frame.set_frame_index(0);
        set_aerial(frame, true);
        for _ in 0..4 {
            frame.render_once(&gpu_wall, &cam, &LightSettings::default());
        }
        let on = svet_render::debug::read_rgba8(device, queue, frame.target());
        frame.reset_history();
        frame.set_frame_index(0);
        set_aerial(frame, false);
        for _ in 0..4 {
            frame.render_once(&gpu_wall, &cam, &LightSettings::default());
        }
        let off = svet_render::debug::read_rgba8(device, queue, frame.target());
        let diff = max_roi_diff(&on, &off, 96, 16..26);
        println!("10-deg sunset shadowed wall at {label}: max diff vs aerial off = {diff}/255");
        assert!(
            diff <= 2,
            "10-deg sunset behind solid wall at {label} must stay within 2/255 of aerial off, got {diff}/255"
        );
    }

    let cam_open = Camera {
        position: Vec3::new(64.0, 376.0, 20.0),
        yaw: std::f32::consts::FRAC_PI_2,
        pitch: -0.04,
        vfov: 0.28,
    };
    frame.reset_history();
    set_aerial(frame, true);
    frame.render_once(&gpu_wall, &cam_open, &LightSettings::default());
    let open_on = svet_render::debug::read_rgba8(device, queue, frame.target());
    frame.reset_history();
    set_aerial(frame, false);
    frame.render_once(&gpu_wall, &cam_open, &LightSettings::default());
    let open_off = svet_render::debug::read_rgba8(device, queue, frame.target());
    let open_diff = max_roi_diff(&open_on, &open_off, 96, 20..34);
    println!("10-deg sunset open control: max diff vs aerial off = {open_diff}/255");
    assert!(
        open_diff >= 18,
        "open sunlit sunset must scatter strongly, got {open_diff}/255"
    );
}

fn check_canyon_rotation_2deg(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &mut Frame,
    table: &MaterialTable,
    dark_cliff: MaterialId,
) {
    let canyon_world = World::generate(
        ChunkExtent::new([0, 0, 0], [4, 8, 2]),
        &BrickSource(move |p: [i32; 3]| {
            if p[2] < 16 || ((424..432).contains(&p[1]) && p[2] < 112) {
                return dark_cliff;
            }
            if p[0] >= 152 && (272..432).contains(&p[1]) && p[2] < 48 {
                return dark_cliff;
            }
            AIR
        }),
        table,
    )
    .with_voxel_size(0.50);
    let gpu_canyon = sync(device, queue, &canyon_world);
    let el10 = 10f32.to_radians();
    let sun_canyon = {
        let v = Vec3::new(el10.cos() * 0.90, el10.cos() * 0.436, el10.sin()).normalize();
        [v.x, v.y, v.z]
    };
    frame
        .light_mut()
        .set_light_hooks(svet_render::settings::LightHooks {
            sky_rays_off: true,
            ..Default::default()
        });
    frame.set_lighting(Lighting {
        lamp: false,
        filter: false,
        exposure: Exposure::Manual(9e-4),
        tone_map: ToneMap::Aces,
        ..Lighting::default()
    });
    frame.set_sky(Some(Sky {
        altitude_zero_z: 16.0,
        haze: 50.0,
        mist: svet_render::sky::Mist {
            density_per_km: 30.0,
            falloff_m: 12.0,
            base_m: 0.0,
            g: 0.6,
        },
        ..Sky::new(Body::sun(sun_canyon), Body::moon(sun_canyon.map(|c| -c)))
    }));
    set_aerial(frame, true);

    let (cw, ch, vfov) = (96usize, 54usize, 0.65f32);
    let cam_a = Camera {
        position: Vec3::new(100.0, 40.0, 26.0),
        yaw: std::f32::consts::FRAC_PI_2,
        pitch: 0.0,
        vfov,
    };
    let cam_b = Camera {
        yaw: cam_a.yaw + 2.0f32.to_radians(),
        ..cam_a
    };
    frame.reset_history();
    frame.render_once(&gpu_canyon, &cam_a, &LightSettings::default());
    let img_a = svet_render::debug::read_rgba8(device, queue, frame.target());
    frame.reset_history();
    frame.render_once(&gpu_canyon, &cam_b, &LightSettings::default());
    let img_b = svet_render::debug::read_rgba8(device, queue, frame.target());

    let lit_side: f32 = (8..20).map(|x| px_luma(&img_a, cw, x, 24)).sum::<f32>() / 12.0;
    let shd_side: f32 = (56..68).map(|x| px_luma(&img_a, cw, x, 24)).sum::<f32>() / 12.0;
    println!("canyon >96m sunset haze: lit={lit_side:.2}/255 shadowed={shd_side:.2}/255");
    assert!(
        lit_side - shd_side >= 12.0,
        "canyon >96m cliff shadow edge must span view: lit={lit_side:.2} shadowed={shd_side:.2}"
    );

    let tan_v = (0.5 * vfov).tan();
    let tan_h = tan_v * (cw as f32 / ch as f32);
    let (fwd_a, right_a, up_a) = cam_a.basis();
    let (fwd_b, right_b, up_b) = cam_b.basis();
    let mut shifts = Vec::new();
    for yb in 18..27 {
        let ndc_y = 1.0 - 2.0 * (yb as f32 + 0.5) / ch as f32;
        for xb in 6..66 {
            let ndc_x = 2.0 * (xb as f32 + 0.5) / cw as f32 - 1.0;
            let dir = (fwd_b + right_b * (ndc_x * tan_h) + up_b * (ndc_y * tan_v)).normalize();
            let dz = dir.dot(fwd_a);
            if dz <= 1e-4 {
                continue;
            }
            let fx = (0.5 * (dir.dot(right_a) / (dz * tan_h) + 1.0)) * cw as f32 - 0.5;
            let fy = (0.5 * (1.0 - dir.dot(up_a) / (dz * tan_v))) * ch as f32 - 0.5;
            if fx >= 2.0 && fx + 2.0 < cw as f32 && fy >= 2.0 && fy + 2.0 < ch as f32 {
                let (x0, y0) = (fx.floor() as usize, fy.floor() as usize);
                let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
                let la0 =
                    px_luma(&img_a, cw, x0, y0) * (1.0 - tx) + px_luma(&img_a, cw, x0 + 1, y0) * tx;
                let la1 = px_luma(&img_a, cw, x0, y0 + 1) * (1.0 - tx)
                    + px_luma(&img_a, cw, x0 + 1, y0 + 1) * tx;
                let la = la0 * (1.0 - ty) + la1 * ty;
                shifts.push((px_luma(&img_b, cw, xb, yb) - la).abs());
            }
        }
    }
    shifts.sort_by(f32::total_cmp);
    let p99 = shifts[(shifts.len() * 99 / 100).min(shifts.len() - 1)];
    println!("canyon 2-deg rotation haze shift: p99={p99:.2}/255");
    assert!(
        p99 <= 2.0,
        "2-deg camera rotation across >96m canyon cliff shadow edge must have p99 <= 2/255, got {p99:.2}/255"
    );
}

fn check_valley_vs_hilltop(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &mut Frame,
    table: &MaterialTable,
    dark: MaterialId,
) {
    // 0.50 m voxels: floor z < 24 (12 m), valley ridges z < 64 (32 m -> exact 20.0 m ridges!),
    // hilltop lowlands z < 8 (4 m -> 8 m drop around the equal-altitude 12 m hilltop).
    let build_landform = |enclosed_valley: bool| {
        World::generate(
            ChunkExtent::new([0, 0, 0], [5, 4, 2]),
            &BrickSource(move |p: [i32; 3]| {
                let [x, y, z] = p;
                if (144..176).contains(&x) && (128..136).contains(&y) && z < 64 {
                    return dark;
                }
                if (144..176).contains(&x) && (40..136).contains(&y) {
                    return if z < 24 { dark } else { AIR };
                }
                let top = if enclosed_valley {
                    if y < 184 { 64 } else { 24 }
                } else {
                    8
                };
                if z < top { dark } else { AIR }
            }),
            table,
        )
        .with_voxel_size(0.50)
    };
    let gpu_valley = sync(device, queue, &build_landform(true));
    let gpu_hilltop = sync(device, queue, &build_landform(false));

    let el38 = 38f32.to_radians();
    let sun_v = [0.0, el38.cos(), el38.sin()];
    frame.set_lighting(Lighting {
        lamp: false,
        filter: false,
        exposure: Exposure::Manual(8e-4),
        tone_map: ToneMap::Identity,
        ..Lighting::default()
    });
    frame
        .light_mut()
        .set_light_hooks(svet_render::settings::LightHooks {
            sky_rays_off: true,
            ..Default::default()
        });
    frame.set_sky(Some(Sky {
        altitude_zero_z: 24.0,
        haze: 1.0,
        mist: svet_render::sky::Mist {
            density_per_km: 12.0,
            falloff_m: 10.0,
            base_m: 0.0,
            g: 0.5,
        },
        ..Sky::new(Body::sun(sun_v), Body::moon(sun_v.map(|c| -c)))
    }));

    let cam = Camera {
        position: Vec3::new(160.0, 64.0, 28.0),
        yaw: std::f32::consts::FRAC_PI_2,
        pitch: 0.0,
        vfov: 0.35,
    };
    let measure_mist = |f: &mut Frame, gpu: &GpuWorld| -> f32 {
        f.reset_history();
        set_aerial(f, true);
        f.render_once(gpu, &cam, &LightSettings::default());
        let on = svet_render::debug::read_rgba8(device, queue, f.target());
        f.reset_history();
        set_aerial(f, false);
        f.render_once(gpu, &cam, &LightSettings::default());
        let off = svet_render::debug::read_rgba8(device, queue, f.target());
        let mut sum = 0.0f32;
        for y in 20..34 {
            for x in 36..60 {
                sum += (px_linear_luma(&on, 96, x, y) - px_linear_luma(&off, 96, x, y)).max(0.0);
            }
        }
        sum / (14.0 * 24.0)
    };
    let valley_mist = measure_mist(frame, &gpu_valley);
    let hilltop_mist = measure_mist(frame, &gpu_hilltop);
    let ratio = valley_mist / hilltop_mist.max(1e-6);
    println!("valley linear mist={valley_mist:.5} vs hilltop={hilltop_mist:.5} ({ratio:.2}x)");
    assert!(
        hilltop_mist >= 0.005 && ratio > 1.8,
        "valley floor enclosed by 20 m ridges must scatter > 1.8x hilltop mist: valley={valley_mist:.5} hilltop={hilltop_mist:.5} ({ratio:.2}x)"
    );
}

fn check_indoor_sunbeam_wisps_and_roof(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &mut Frame,
    table: &MaterialTable,
    dark: MaterialId,
) {
    let hall_world = World::generate(
        ChunkExtent::new([0, 0, 0], [2, 2, 2]),
        &BrickSource(move |p: [i32; 3]| {
            let [x, y, z] = p;
            if !(16..112).contains(&x) || !(16..112).contains(&y) || !(16..96).contains(&z) {
                return AIR;
            }
            let shell =
                !(24..104).contains(&x) || !(24..104).contains(&y) || !(24..88).contains(&z);
            if !shell || (x >= 104 && (48..96).contains(&y) && (40..80).contains(&z)) {
                AIR
            } else {
                dark
            }
        }),
        table,
    );
    let gpu_hall = sync(device, queue, &hall_world);
    let el18 = 18f32.to_radians();
    let sun_east = [el18.cos(), 0.0, el18.sin()];
    frame.set_lighting(Lighting {
        lamp: false,
        filter: false,
        exposure: Exposure::Manual(0.10),
        tone_map: ToneMap::Identity,
        ..Lighting::default()
    });
    frame.set_sky(Some(Sky {
        altitude_zero_z: 16.0,
        haze: 1.0,
        mist: svet_render::sky::Mist {
            density_per_km: 40.0,
            falloff_m: 12.0,
            base_m: 0.0,
            g: 0.6,
        },
        ..Sky::new(Body::sun(sun_east), Body::moon(sun_east.map(|c| -c)))
    }));

    let cam_roof = Camera {
        position: Vec3::new(64.5, 42.5, 54.5),
        yaw: -std::f32::consts::FRAC_PI_2,
        pitch: 0.0,
        vfov: 0.7,
    };
    frame.reset_history();
    set_aerial(frame, true);
    frame.render_once(&gpu_hall, &cam_roof, &LightSettings::default());
    let roof_on = svet_render::debug::read_rgba8(device, queue, frame.target());
    frame.reset_history();
    set_aerial(frame, false);
    frame.render_once(&gpu_hall, &cam_roof, &LightSettings::default());
    let roof_off = svet_render::debug::read_rgba8(device, queue, frame.target());
    let roof_leak = roof_on
        .chunks_exact(4)
        .zip(roof_off.chunks_exact(4))
        .flat_map(|(a, b)| (0..3).map(move |k| a[k].abs_diff(b[k])))
        .max()
        .unwrap_or(0);
    assert_eq!(roof_leak, 0, "closed roof mist leak: {roof_leak}/255");

    let cam_beam = Camera {
        position: Vec3::new(68.5, 28.5, 50.5),
        yaw: std::f32::consts::FRAC_PI_2,
        pitch: 0.0,
        vfov: 0.85,
    };
    frame.reset_history();
    frame.set_dt(0.0);
    set_aerial(frame, false);
    frame.render_once(&gpu_hall, &cam_beam, &LightSettings::default());
    let beam_off = svet_render::debug::read_rgba8(device, queue, frame.target());

    frame.reset_history();
    frame.set_frame_index(0);
    set_aerial(frame, true);
    frame.set_dt(0.0);
    // Settle past `still >= 8` at `dt = 0` so temporal history is fully converged.
    for _ in 0..9 {
        frame.render_once(&gpu_hall, &cam_beam, &LightSettings::default());
    }
    let beam_t0 = svet_render::debug::read_rgba8(device, queue, frame.target());
    // One extra `dt = 0` frame past `still >= 8` must remain bit-identical.
    frame.render_once(&gpu_hall, &cam_beam, &LightSettings::default());
    let beam_t0_freeze = svet_render::debug::read_rgba8(device, queue, frame.target());
    let freeze_diff = beam_t0
        .chunks_exact(4)
        .zip(beam_t0_freeze.chunks_exact(4))
        .flat_map(|(a, b)| (0..3).map(move |k| a[k].abs_diff(b[k])))
        .max()
        .unwrap_or(0);
    assert_eq!(
        freeze_diff, 0,
        "stationary dt=0 sunbeam past still>=8 must freeze bit-identically: {freeze_diff}/255"
    );
    // Advance stationary time past `still >= 8` WITHOUT `reset_history()` to prove wisps drift.
    frame.set_dt(2.0);
    for _ in 0..11 {
        frame.render_once(&gpu_hall, &cam_beam, &LightSettings::default());
    }
    let beam_t1 = svet_render::debug::read_rgba8(device, queue, frame.target());

    let mut core_lumas = Vec::new();
    let mut max_drift = 0.0f32;
    for y in 20..32 {
        for x in 20..76 {
            let l_off = px_luma(&beam_off, 96, x, y);
            let l0 = (px_luma(&beam_t0, 96, x, y) - l_off).max(0.0);
            let l1 = (px_luma(&beam_t1, 96, x, y) - l_off).max(0.0);
            core_lumas.push(l0);
            max_drift = max_drift.max((l1 - l0).abs());
        }
    }
    core_lumas.sort_by(f32::total_cmp);
    let p10 = core_lumas[core_lumas.len() / 10];
    let p90 = core_lumas[core_lumas.len() * 9 / 10];
    let wisp_ratio = p90 / p10.max(1e-3);
    println!(
        "indoor sunbeam wisps: p10={p10:.2} p90={p90:.2} ({wisp_ratio:.2}x), drift={max_drift:.2}"
    );
    assert!(
        p10 >= 3.0 && wisp_ratio >= 1.30 && max_drift >= 2.0,
        "indoor sunbeam wisps: p10={p10:.2} p90={p90:.2} ratio={wisp_ratio:.2}x drift={max_drift:.2}"
    );
}

#[test]
#[ignore = "soak"]
fn sunset_walls_canyon_rotation_valley_fog_and_indoor_wisps() {
    let Some((device, queue)) = support::software_device(128 << 20) else {
        return;
    };
    let mut table = MaterialTable::new();
    let stone = table.push(Material {
        albedo: [0.56, 0.56, 0.56],
        ..Material::named("limestone")
    });
    let dark = table.push(Material {
        albedo: [0.02, 0.02, 0.02],
        ..Material::named("dark stone")
    });
    let mut frame = Frame::new(&device, &queue, 96, 54);
    check_sunset_walls_30m_and_150m(&device, &queue, &mut frame, &table, stone);
    check_canyon_rotation_2deg(&device, &queue, &mut frame, &table, dark);
    check_valley_vs_hilltop(&device, &queue, &mut frame, &table, dark);
    check_indoor_sunbeam_wisps_and_roof(&device, &queue, &mut frame, &table, dark);
}
