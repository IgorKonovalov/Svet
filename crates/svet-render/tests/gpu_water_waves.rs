//! Toroidal 2D shallow-water heightfield, bathymetry shoaling, Neumann shoreline reflection and
//! `hit.wgsl` surface-normal coupling (ADR-0135, Plan 0184 Phase 2).

mod support;

use std::f32::consts::FRAC_PI_2;

use support::device;
use svet_render::debug::{
    liquid_rec, read_buffer, read_rgba8, water_wave_bathy, water_wave_dispatches,
    water_wave_height, water_wave_origin,
};
use svet_render::test_support::{FrameOnce, FrameSetters, read_f32_texels};
use svet_render::{
    Camera, FRAME_PASSES, Frame, GpuWorld, LightSettings, LiquidParams, PassTimer, WATER_WAVE_RES,
    WATER_WAVE_TEXEL_M, WaveImpulse,
    exposure::Exposure,
    glam::Vec3,
    settings::{Lighting, LookSettings, ToneMap, ViewMode},
    sky::{Body as SkyLightBody, SUN_ANGULAR_RADIUS, Sky},
    wgpu,
};
use svet_world::*;

fn sync_world(device: &wgpu::Device, queue: &wgpu::Queue, world: &World) -> GpuWorld {
    let mut gpu = GpuWorld::new(device, queue, world.extent());
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    gpu.sync(world, &mut enc).expect("sync");
    queue.submit([enc.finish()]);
    gpu
}

fn linear_frame(device: &wgpu::Device, queue: &wgpu::Queue, w: u32, h: u32) -> Frame {
    let mut frame = Frame::new(device, queue, w, h);
    frame.set_lighting(Lighting {
        lamp: false,
        filter: false,
        tone_map: ToneMap::Identity,
        exposure: Exposure::Manual(1.0),
        ..Lighting::default()
    });
    frame.set_look(LookSettings {
        view: ViewMode::Shaded,
        ..LookSettings::default()
    });
    frame.set_liquid(&LiquidParams::default());
    frame
}

fn decode_octa16_u32(packed: u32) -> [f32; 3] {
    let x = ((packed & 0xFFFF) as i16) as f32 / 32767.0;
    let y = ((packed >> 16) as i16) as f32 / 32767.0;
    let mut dx = x;
    let mut dy = y;
    let dz = 1.0 - dx.abs() - dy.abs();
    if dz < 0.0 {
        let ox = dx;
        let oy = dy;
        dx = (1.0 - oy.abs()) * if ox >= 0.0 { 1.0 } else { -1.0 };
        dy = (1.0 - ox.abs()) * if oy >= 0.0 { 1.0 } else { -1.0 };
    }
    let len = (dx * dx + dy * dy + dz * dz).sqrt();
    [dx / len, dy / len, dz / len]
}

fn read_liquid_normals(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &Frame,
    count: usize,
) -> Vec<[f32; 3]> {
    let buf = liquid_rec(frame).expect("liquid_rec allocated");
    let bytes = read_buffer(device, queue, buf, 0, (count * 16) as u64);
    bytes
        .chunks_exact(16)
        .map(|px| {
            let w2 = u32::from_le_bytes(px[8..12].try_into().unwrap());
            decode_octa16_u32(w2)
        })
        .collect()
}

fn wrap_idx(gx: i32, gy: i32) -> usize {
    let res = WATER_WAVE_RES as i32;
    let ux = gx & (res - 1);
    let uy = gy & (res - 1);
    (uy as usize) * (WATER_WAVE_RES as usize) + (ux as usize)
}

/// Plan 0184 Phase 2: dry worlds allocate `+0 B`, run `0` `"water wave"` dispatches even when
/// `push_wave_impulses` is called, and render byte-identically.
#[test]
fn dry_worlds_allocate_zero_bytes_run_zero_dispatches_and_render_identically() {
    let Some((device, queue)) = device() else {
        return;
    };
    let mut table = MaterialTable::new();
    let rock = table.push(Material::named("rock"));
    let dry_world = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(move |v: [i32; 3]| {
            if v[2] < 12 || (v[0] > 28 && v[0] < 36 && v[1] > 28 && v[1] < 36 && v[2] < 20) {
                rock
            } else {
                AIR
            }
        }),
        &table,
    );
    let dry_gpu = sync_world(&device, &queue, &dry_world);
    assert!(!dry_gpu.has_liquid());

    let mut frame = linear_frame(&device, &queue, 32, 24);
    frame.set_sky(Some(Sky::uniform(1.0)));
    let base_bytes = frame.frame_bytes();
    let camera = Camera {
        position: Vec3::new(32.0, 12.0, 26.0),
        yaw: FRAC_PI_2,
        pitch: -0.55,
        vfov: 1.0,
    };
    let light = LightSettings::at_eye();

    frame.render(&dry_gpu, &camera, &light);
    let px_baseline = read_rgba8(&device, &queue, frame.target());
    assert_eq!(frame.frame_bytes(), base_bytes, "dry world must add +0 B");
    assert_eq!(water_wave_dispatches(&frame), 0);
    assert!(water_wave_height(&frame).is_none());
    assert!(water_wave_bathy(&frame).is_none());

    frame.restart_as_new();
    frame.push_wave_impulses(&[WaveImpulse {
        pos_xy_m: [3.2, 3.2],
        z_surf_m: 1.2,
        radius_m: 0.5,
        dv_dt_m3_s: 4.0,
        vel_xy_m_s: [1.5, -0.5],
        _pad: 0.0,
    }]);
    let ww_slot = FRAME_PASSES
        .iter()
        .position(|&n| n == "water wave")
        .expect("water wave slot in FRAME_PASSES");
    let hit_slot = FRAME_PASSES
        .iter()
        .position(|&n| n == "hit")
        .expect("hit slot in FRAME_PASSES");
    assert_eq!(
        ww_slot + 1,
        hit_slot,
        "`water wave` must sit immediately before `hit` in FRAME_PASSES"
    );

    if let Some(timer) = PassTimer::with_passes(&device, &queue, FRAME_PASSES.len() as u32) {
        let p = frame.params(&dry_gpu, &camera, &light);
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        frame.encode(&mut enc, &dry_gpu, &p, Some(&timer));
        timer.resolve(&mut enc);
        queue.submit([enc.finish()]);
        let ms = timer.read_all_ms();
        assert_eq!(
            ms[ww_slot], 0.0,
            "dry world `water wave` timer must be 0.0 ms"
        );
    } else {
        frame.render(&dry_gpu, &camera, &light);
    }
    let px_with_impulses = read_rgba8(&device, &queue, frame.target());
    assert_eq!(
        frame.frame_bytes(),
        base_bytes,
        "dry world must stay at +0 B"
    );
    assert_eq!(water_wave_dispatches(&frame), 0);
    assert!(water_wave_height(&frame).is_none());
    assert_eq!(
        px_baseline, px_with_impulses,
        "dry world rendering must stay byte-identical when wave impulses are pushed"
    );
}

/// Plan 0184 Phase 2: a central `WaveImpulse` on a mirror-still `3.0 m` pond radiates an
/// isotropic circular wave crest whose radial slope `|n.xy|` at `r = 3.0 m` agrees across
/// `+-x`/`+-y` within `5 %`, absorbs to `< 1e-4` in the outer `4.0 m` sponge with `0` wrap spikes,
/// and produces `0` `NaN`/`Inf` texels across `dt = 50 ms` multi-substep stress.
#[test]
fn central_impulse_radiates_isotropic_crest_absorbs_in_sponge_and_survives_50ms_dt() {
    let Some((device, queue)) = device() else {
        return;
    };
    // 14 x 4 chunks at 0.10 m = 89.6 m x 25.6 m (spanning past the 76.8 m toroidal X ring while
    // covering the [-4.1 m, +4.1 m] nadir view); 3.0 m deep pond (`floor_z = 10`, `water_top_z = 40`).
    let mut table = MaterialTable::new();
    let floor_id = table.push(Material::named("bed"));
    let water_id = table.push(Material::liquid(
        "pond",
        LiquidOptics {
            wave_scale: 1.0,
            ..LiquidOptics::default()
        },
    ));
    let world = World::generate(
        ChunkExtent::new([-7, -2, 0], [7, 2, 1]),
        &FnSource(move |v: [i32; 3]| {
            if v[2] < 10 {
                floor_id
            } else if v[2] < 40 {
                water_id
            } else {
                AIR
            }
        }),
        &table,
    )
    .with_voxel_size(0.10);
    let gpu = sync_world(&device, &queue, &world);

    // 65 x 65 nadir camera 10.0 m above z_surf = 4.0 m (`z = 140` vox) with
    // `tan(vfov/2) = 4.0625 / 10.0` so pixels (56, 32), (8, 32), (32, 8), (32, 56) land at exact
    // `(+-3.0 m, 0)` and `(0, +-3.0 m)` on the water surface.
    let mut frame = linear_frame(&device, &queue, 65, 65);
    frame.set_sky(Some(Sky::uniform(1.0)));
    frame.set_dt(1.0 / 60.0);
    let tan_half = 4.0625_f32 / 10.0;
    let camera = Camera {
        position: Vec3::new(0.0, 0.0, 140.0),
        yaw: 0.0,
        pitch: -FRAC_PI_2,
        vfov: 2.0 * tan_half.atan(),
    };
    let light = LightSettings::at_eye();

    frame.push_wave_impulses(&[WaveImpulse {
        pos_xy_m: [0.0, 0.0],
        z_surf_m: 4.0,
        radius_m: 0.48,
        dv_dt_m3_s: 4.5,
        vel_xy_m_s: [0.0, 0.0],
        _pad: 0.0,
    }]);

    // Step 33 frames (`0.55 s` -> `c * t = 5.425 * 0.55 = 2.98 m`) so the circular crest passes
    // `r = 3.0 m`.
    for _ in 0..33 {
        frame.render_once(&gpu, &camera, &light);
    }
    let normals = read_liquid_normals(&device, &queue, &frame, 65 * 65);
    let slope_at = |px: usize, py: usize| -> f32 {
        let n = normals[py * 65 + px];
        (n[0] * n[0] + n[1] * n[1]).sqrt()
    };
    let s_px = slope_at(56, 32);
    let s_mx = slope_at(8, 32);
    let s_py = slope_at(32, 8);
    let s_my = slope_at(32, 56);
    let slopes = [s_px, s_mx, s_py, s_my];
    let s_min = slopes.into_iter().fold(f32::INFINITY, f32::min);
    let s_max = slopes.into_iter().fold(0.0_f32, f32::max);
    println!(
        "r = 3.0 m cardinal slopes |n.xy|: +x={s_px:.6} -x={s_mx:.6} +y={s_py:.6} -y={s_my:.6}"
    );
    assert!(
        s_min > 0.008,
        "expected prominent circular wave slope at r = 3.0 m, got {slopes:?}"
    );
    let spread = (s_max - s_min) / s_max;
    assert!(
        spread <= 0.05,
        "cardinal radial slopes at r = 3.0 m must agree within 5 %, got {:.2}% ({slopes:?})",
        spread * 100.0
    );

    // Multi-substep `dt = 50 ms` stress + boundary sponge absorption & zero toroidal wrap check:
    // inject an impulse near the +x sponge (`x = +32.0 m`, 6.4 m inside `+38.4 m`) plus a strong
    // diagonal wake impulse, then step 48 frames at `dt = 50 ms` (`2.40 s`, 4 substeps/frame).
    // Reuse `frame` at `8 x 8` so lavapipe compiles pipelines once instead of twice.
    frame.set_sizes([8, 8], [8, 8]);
    frame.restart_as_new();
    frame.set_dt(0.050);
    frame.push_wave_impulses(&[
        WaveImpulse {
            pos_xy_m: [32.0, 0.0],
            z_surf_m: 4.0,
            radius_m: 0.50,
            dv_dt_m3_s: 3.0,
            vel_xy_m_s: [0.0, 0.0],
            _pad: 0.0,
        },
        WaveImpulse {
            pos_xy_m: [0.0, 0.0],
            z_surf_m: 4.0,
            radius_m: 0.40,
            dv_dt_m3_s: 12.0,
            vel_xy_m_s: [5.0, -3.5],
            _pad: 0.0,
        },
    ]);
    for step in 0..48 {
        frame.render_once(&gpu, &camera, &light);
        if step > 0 {
            assert_eq!(
                water_wave_dispatches(&frame),
                4,
                "dt = 50 ms steady frame must run 4 CFL-clamped substeps"
            );
        }
    }

    let tex = water_wave_height(&frame).expect("water wave height allocated");
    let raw = read_f32_texels(&device, &queue, &tex);
    assert_eq!(raw.len(), (WATER_WAVE_RES * WATER_WAVE_RES * 2) as usize);
    let non_finite = raw.iter().filter(|v| !v.is_finite()).count();
    assert_eq!(
        non_finite, 0,
        "expected 0 NaN/Inf texels across 512x512 grid"
    );

    let origin = water_wave_origin(&frame);
    let res_i = WATER_WAVE_RES as i32;
    let mut max_outer_sponge_eta = 0.0_f32;
    let mut max_wrapped_minus_x_eta = 0.0_f32;
    for ry in 0..res_i {
        for rx in 0..res_i {
            let gx = origin[0] + rx;
            let gy = origin[1] + ry;
            let eta = raw[2 * wrap_idx(gx, gy)].abs();
            let d_edge = rx.min(res_i - 1 - rx).min(ry).min(res_i - 1 - ry);
            // Outer border of the 4.0 m sponge (within 0.60 m = 4 texels of the perimeter).
            if d_edge < 4 {
                max_outer_sponge_eta = max_outer_sponge_eta.max(eta);
            }
            // Opposite `-x` side (`x in [-38.4 m, -28.0 m]`): central impulse at `0.0 m` traveled
            // at most `5.425 * 2.40 = 13.0 m`, so any energy at `x < -28.0 m` would be a toroidal
            // wrap spike from the `+32.0 m` impulse crossing `+38.4 m -> -38.4 m`.
            let x_m = (gx as f32 + 0.5) * WATER_WAVE_TEXEL_M;
            if x_m < -28.0 {
                max_wrapped_minus_x_eta = max_wrapped_minus_x_eta.max(eta);
            }
        }
    }
    println!(
        "50 ms stress: max_outer_sponge_eta={max_outer_sponge_eta:.7}, max_wrapped_minus_x_eta={max_wrapped_minus_x_eta:.7}"
    );
    assert!(
        max_outer_sponge_eta < 1e-4,
        "outer sponge border must absorb waves below 1e-4, got {max_outer_sponge_eta}"
    );
    assert!(
        max_wrapped_minus_x_eta < 1e-4,
        "expected 0 toroidal wrap spikes on -x border, got {max_wrapped_minus_x_eta}"
    );
}

/// Plan 0184 Phase 2: depth shoaling (`c = sqrt(g * H)`) propagates a wave crest `>= 1.8x`
/// farther across a `3.0 m`-deep basin than across a `0.25 m` sandbar over `0.8 s`.
#[test]
fn deep_basin_propagates_crest_at_least_1_8x_farther_than_shallow_sandbar() {
    let Some((device, queue)) = device() else {
        return;
    };
    let mut frame = linear_frame(&device, &queue, 8, 8);
    frame.set_dt(1.0 / 60.0);
    let light = LightSettings::at_eye();

    let measure_crest_radius = |frame: &mut Frame, depth_vox: i32| -> f32 {
        // 0.05 m voxels: `water_top_z = 64` (`z_surf_m = 3.20 m`), `floor_z = 64 - depth_vox`
        // (`depth_vox = 60` -> exact `3.00 m`; `depth_vox = 5` -> exact `0.25 m`).
        let floor_z = 64 - depth_vox;
        let mut table = MaterialTable::new();
        let bed = table.push(Material::named("sand"));
        let water = table.push(Material::liquid("water", LiquidOptics::default()));
        let world = World::generate(
            ChunkExtent::new([-1, -1, 0], [3, 1, 2]),
            &FnSource(move |v: [i32; 3]| {
                if v[2] < floor_z {
                    bed
                } else if v[2] < 64 {
                    water
                } else {
                    AIR
                }
            }),
            &table,
        )
        .with_voxel_size(0.05);
        let gpu = sync_world(&device, &queue, &world);
        let cam = Camera {
            position: Vec3::new(0.0, 0.0, 80.0),
            yaw: 0.0,
            pitch: -FRAC_PI_2,
            vfov: 0.5,
        };
        frame.restart_as_new();
        frame.push_wave_impulses(&[WaveImpulse {
            pos_xy_m: [0.0, 0.0],
            z_surf_m: 3.20,
            radius_m: 0.36,
            dv_dt_m3_s: 3.0,
            vel_xy_m_s: [0.0, 0.0],
            _pad: 0.0,
        }]);
        // 48 frames at 1/60 s = 0.80 s.
        for _ in 0..48 {
            frame.render_once(&gpu, &cam, &light);
        }
        let tex = water_wave_height(frame).expect("water wave height");
        let raw = read_f32_texels(&device, &queue, &tex);
        let mut best_r = 0.0_f32;
        let mut best_eta = 0.0_f32;
        // Scan along +x (`gy = 0`, `y = +0.075 m`) past the central trough (`gx >= 3`).
        for gx in 3..64 {
            let eta = raw[2 * wrap_idx(gx, 0)];
            if eta > best_eta {
                best_eta = eta;
                best_r = (gx as f32 + 0.5) * WATER_WAVE_TEXEL_M;
            }
        }
        assert!(
            best_eta > 1e-3,
            "depth_vox={depth_vox}: expected positive leading crest, got {best_eta}"
        );
        best_r
    };

    let r_deep = measure_crest_radius(&mut frame, 60);
    let r_shallow = measure_crest_radius(&mut frame, 5);
    let ratio = r_deep / r_shallow.max(1e-3);
    println!(
        "0.8 s shoaling crest radii: deep(3.0m)={r_deep:.3} m, shallow(0.25m)={r_shallow:.3} m, ratio={ratio:.2}x"
    );
    assert!(
        ratio >= 1.8,
        "expected 3.0 m basin crest to travel >= 1.8x farther than 0.25 m sandbar over 0.8 s, got {ratio:.2}x ({r_deep:.3} m vs {r_shallow:.3} m)"
    );
}

/// Plan 0184 Phase 2: an unbroken solid stone pier wall reflects incident waves via homogeneous
/// Neumann boundary (`|eta| < 1e-4` behind the wall and non-zero reflected amplitude in front).
#[test]
fn solid_stone_pier_reflects_waves_with_under_1e_4_leakage_behind_wall() {
    let Some((device, queue)) = device() else {
        return;
    };
    let mut frame = linear_frame(&device, &queue, 8, 8);
    frame.set_dt(1.0 / 60.0);
    let light = LightSettings::at_eye();
    let cam = Camera {
        position: Vec3::new(0.0, 0.0, 60.0),
        yaw: 0.0,
        pitch: -FRAC_PI_2,
        vfov: 0.5,
    };

    let run_pond = |frame: &mut Frame, with_pier: bool| -> Vec<f32> {
        let mut table = MaterialTable::new();
        let stone = table.push(Material::named("pier_stone"));
        let water = table.push(Material::liquid("pond", LiquidOptics::default()));
        // 3.0 m deep pond (`floor_z = 10`, `water_top_z = 40` at 0.10 m); unbroken stone pier wall
        // at `x in [1.8 m, 2.4 m]` (`v[0] in 18..24`, rising to `z = 52` above water `z = 40`).
        let world = World::generate(
            ChunkExtent::new([-3, -3, 0], [3, 3, 1]),
            &FnSource(move |v: [i32; 3]| {
                if v[2] < 10 || (with_pier && (18..24).contains(&v[0]) && v[2] < 52) {
                    stone
                } else if v[2] < 40 {
                    water
                } else {
                    AIR
                }
            }),
            &table,
        )
        .with_voxel_size(0.10);
        let gpu = sync_world(&device, &queue, &world);
        frame.restart_as_new();
        frame.push_wave_impulses(&[WaveImpulse {
            pos_xy_m: [0.0, 0.0],
            z_surf_m: 4.0,
            radius_m: 0.40,
            dv_dt_m3_s: 4.0,
            vel_xy_m_s: [0.0, 0.0],
            _pad: 0.0,
        }]);
        // 32 frames at 1/60 s = 0.533 s (`c * t = 2.89 m`: open wave crest reaches x ~ 2.9 m
        // beyond the x = 1.8..2.4 m pier, while the pier-reflected crest sits at x ~ 0.7 m).
        for _ in 0..32 {
            frame.render_once(&gpu, &cam, &light);
        }
        let tex = water_wave_height(frame).expect("water wave height");
        read_f32_texels(&device, &queue, &tex)
    };

    let raw_pier = run_pond(&mut frame, true);
    let raw_open = run_pond(&mut frame, false);

    // Check every texel behind the unbroken pier wall (`x > 2.55 m` -> `gx >= 17`, inside the
    // resident `[-19.2 m, +19.2 m]` pond).
    let mut max_behind_pier = 0.0_f32;
    let mut max_open_beyond = 0.0_f32;
    for gy in -80..80 {
        for gx in 17..90 {
            let idx = 2 * wrap_idx(gx, gy);
            max_behind_pier = max_behind_pier.max(raw_pier[idx].abs());
            max_open_beyond = max_open_beyond.max(raw_open[idx].abs());
        }
    }
    // Check reflected wave difference in front of the pier (`x in [0.45 m, 1.65 m]`, `gx in 3..11`).
    let mut max_reflected_diff = 0.0_f32;
    for gx in 3..11 {
        let idx = 2 * wrap_idx(gx, 0);
        max_reflected_diff = max_reflected_diff.max((raw_pier[idx] - raw_open[idx]).abs());
    }
    println!(
        "pier reflection: max_behind_pier={max_behind_pier:.7}, max_open_beyond={max_open_beyond:.5}, max_reflected_diff={max_reflected_diff:.5}"
    );
    assert!(
        max_open_beyond > 2e-3,
        "control pond wave must reach x > 2.55 m, got {max_open_beyond}"
    );
    assert!(
        max_behind_pier < 1e-4,
        "unbroken solid pier wall must keep |eta| < 1e-4 behind wall, got {max_behind_pier}"
    );
    assert!(
        max_reflected_diff > 2e-3,
        "Neumann pier wall must reflect wave energy back in front of wall, got diff {max_reflected_diff}"
    );
}

/// Plan 0184 Phase 3: a `2600 kg/m^3` stone boulder dropped in `svet_physics::BodyWorld` into a
/// `1000 kg/m^3` pond emits `WaterImpulse` splash events that drive `Frame::push_wave_impulses`,
/// perturbing surface normals and Fresnel sky/sun reflection across the pond surface.
#[test]
fn dropped_stone_boulder_splash_perturbs_pond_fresnel_reflection() {
    let Some((device, queue)) = device() else {
        return;
    };
    let mut table = MaterialTable::new();
    let stone_bed = table.push(Material::named("bed"));
    let water_id = table.push(Material::liquid("pond", LiquidOptics::default()));
    let boulder_mat = table.push(Material {
        albedo: [0.38, 0.39, 0.41],
        roughness: 0.85,
        density: 2600,
        friction: 165,
        restitution: 20,
        ..Material::named("granite")
    });
    // 2.4 m deep pond (`floor_z = 8`, `water_top_z = 32` -> `z_surf = 3.20 m` at `0.10 m` voxels).
    let world = World::generate(
        ChunkExtent::new([-1, -1, 0], [1, 1, 1]),
        &FnSource(move |v: [i32; 3]| {
            if v[2] < 8 {
                stone_bed
            } else if v[2] < 32 {
                water_id
            } else {
                AIR
            }
        }),
        &table,
    )
    .with_voxel_size(0.10);
    let gpu = sync_world(&device, &queue, &world);

    let sun = SkyLightBody {
        direction: Vec3::new(0.0, 0.88, 0.475).normalize().to_array(),
        illuminance: [48.0, 44.0, 38.0],
        angular_radius: SUN_ANGULAR_RADIUS,
    };
    let moon = SkyLightBody {
        direction: [0.0, 0.0, -1.0],
        illuminance: [0.0; 3],
        angular_radius: SUN_ANGULAR_RADIUS,
    };
    let sky = Sky::new(sun, moon);
    // Grazing camera looking +y across the pond center `(0, 0, 32)` toward the low sun so surface
    // wave slopes strongly modulate Fresnel reflection + sun glint.
    let camera = Camera {
        position: Vec3::new(0.0, -52.0, 46.0),
        yaw: FRAC_PI_2,
        pitch: -0.28,
        vfov: 0.75,
    };
    let light = LightSettings::at_eye();

    let mut frame = linear_frame(&device, &queue, 20, 16);
    frame.set_sky(Some(sky));
    frame.set_dt(1.0 / 60.0);

    // Control run: 24 frames of calm pond with zero splash impulses.
    for _ in 0..24 {
        frame.render_once(&gpu, &camera, &light);
    }
    let calm_rgba = read_rgba8(&device, &queue, frame.target());
    let calm_normals = read_liquid_normals(&device, &queue, &frame, 20 * 16);

    // Splash run: drop a `2600 kg/m^3` rounded `10^3` stone boulder into the pond with downward
    // entry velocity (`-112` Fixed3/tick = `-2.6 m/s` from `pos.z = 37` voxels) in `BodyWorld`,
    // feeding drained `WaterImpulse`s into `Frame::push_wave_impulses`.
    let boulder_prefab = std::sync::Arc::new(Prefab::from_fn([10, 10, 10], |[x, y, z]| {
        let dx = x as i32 * 2 - 9;
        let dy = y as i32 * 2 - 9;
        let dz = z as i32 * 2 - 9;
        (dx * dx + dy * dy + dz * dz <= 85).then_some(boulder_mat)
    }));
    let mut bw = svet_physics::BodyWorld::default();
    let bid = svet_physics::BodyId(1);
    assert!(bw.spawn_with_id(
        bid,
        svet_physics::BodyKind::Prop,
        boulder_prefab,
        &world.materials(),
        (
            Fixed3([0, 0, 37 * FIXED_ONE]),
            svet_physics::QUAT_Q30_IDENTITY
        ),
        (Fixed3([0, 0, -112]), [0; 3]),
    ));

    frame.restart_as_new();
    let m_per_fixed = 0.10_f32 / (FIXED_ONE as f32);
    let mut total_impulses = 0usize;
    for _ in 0..24 {
        bw.step(&world);
        let drained = bw.drain_water_impulses();
        total_impulses += drained.len();
        let waves: Vec<WaveImpulse> = drained
            .iter()
            .map(|imp| WaveImpulse {
                pos_xy_m: [
                    imp.pos_xy[0] as f32 * m_per_fixed,
                    imp.pos_xy[1] as f32 * m_per_fixed,
                ],
                z_surf_m: imp.z_surf as f32 * m_per_fixed,
                radius_m: (imp.radius as f32 * m_per_fixed).max(0.15),
                dv_dt_m3_s: (imp.dv_sub as f32)
                    * m_per_fixed
                    * m_per_fixed
                    * m_per_fixed
                    * 60.0
                    * 1.35,
                vel_xy_m_s: [
                    imp.vel_xy[0] as f32 * m_per_fixed * 60.0 * 1.5,
                    imp.vel_xy[1] as f32 * m_per_fixed * 60.0 * 1.5,
                ],
                _pad: 0.0,
            })
            .collect();
        if !waves.is_empty() {
            frame.push_wave_impulses(&waves);
        }
        frame.render_once(&gpu, &camera, &light);
    }

    let final_z = bw.get(bid).expect("boulder alive").pos.0[2];
    assert!(
        total_impulses > 0,
        "boulder entry into pond must emit WaterImpulse splash events"
    );
    assert!(
        final_z < 26 * FIXED_ONE,
        "2600 kg/m^3 boulder must sink below z = 32 water surface, got fixed z = {final_z}"
    );

    let splash_rgba = read_rgba8(&device, &queue, frame.target());
    let splash_normals = read_liquid_normals(&device, &queue, &frame, 20 * 16);
    let max_normal_delta = calm_normals
        .iter()
        .zip(&splash_normals)
        .map(|(a, b)| ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt())
        .fold(0.0_f32, f32::max);
    let mut changed_px = 0usize;
    let mut max_channel_diff = 0u8;
    for (c, s) in calm_rgba.chunks_exact(4).zip(splash_rgba.chunks_exact(4)) {
        let diff = (0..3).map(|k| c[k].abs_diff(s[k])).max().unwrap_or(0);
        if diff >= 3 {
            changed_px += 1;
        }
        max_channel_diff = max_channel_diff.max(diff);
    }
    println!(
        "boulder splash Fresnel: impulses={total_impulses}, final_z={final_z}, max_normal_delta={max_normal_delta:.5}, changed_px={changed_px}, max_channel_diff={max_channel_diff}"
    );
    assert!(
        max_normal_delta > 0.015,
        "boulder splash must perturb pond liquid normals, got max_normal_delta={max_normal_delta}"
    );
    assert!(
        changed_px >= 6 && max_channel_diff >= 8,
        "boulder splash waves must perturb Fresnel sky/sun reflection across the pond, got changed_px={changed_px}, max_channel_diff={max_channel_diff}"
    );
}

/// Regression (Plan 0184): appending prop material rows at runtime *after* `GpuWorld::sync` has
/// already uploaded the initial material table (`self.mats.written == true`) must upload the
/// appended rows incrementally on the next `GpuWorld::sync` with zero dirty chunks and zero panic.
#[test]
fn appending_prop_materials_after_initial_sync_uploads_incrementally_without_panic() {
    let Some((device, queue)) = device() else {
        return;
    };
    let mut table = MaterialTable::new();
    let rock = table.push(Material::named("rock"));
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(move |v: [i32; 3]| if v[2] < 8 { rock } else { AIR }),
        &table,
    );
    let (mut writer, _residency) = world.into_writer();
    let mut gpu = sync_world(&device, &queue, writer.world());

    let extra: Vec<Material> = (0..6)
        .map(|i| Material {
            albedo: [0.1 * (i as f32 + 1.0), 0.25, 0.35],
            density: 600,
            ..Material::named(format!("prop_extra_{i}"))
        })
        .collect();
    let ids = writer
        .append_materials(&extra)
        .expect("append 6 prop material rows");
    assert_eq!(ids.len(), 6);

    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    let st = gpu
        .sync(writer.world(), &mut enc)
        .expect("incremental sync after appending materials");
    queue.submit([enc.finish()]);
    assert_eq!(st.writes, 1, "exactly one material-slice belt write");
    assert_eq!(
        st.bytes,
        6 * 64,
        "appended 6 material rows (6 * 64 B) uploaded incrementally"
    );
}
