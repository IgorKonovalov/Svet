//! Plan 0207 Phase 3 GPU tests: wave-Jacobian seabed caustics (`Floor` 1-layer & `Rich`
//! 2-layer chromatic dispersion, solid & `cloud_bsm` shadow collapse), submerged wave-slope
//! volumetric sun shafts (`+20 deg` toward sun, `0` `NaN`/`Inf`), and Snell's-window
//! virtual-depth FSR 2 motion vectors on a `40 m` cliff during horizontal camera pan.

use super::*;
use svet_render::debug::{input_views, liquid_mul};
use svet_render::settings::{Fsr2Settings, LightHooks, UpscalerKind};
use svet_render::test_support::{FrameSetters, project, read_f32_texels};

const LIQ_PRESENT: u32 = 65536;
const LIQ_SUBMERGED: u32 = 131072;
const LIQ_TIR: u32 = 262144;
const LIQ_FLOOR_FOUND: u32 = 1048576;

fn srgb_pixel_to_linear(rgba: &[u8], idx: usize) -> [f32; 3] {
    std::array::from_fn(|c| (f32::from(rgba[idx * 4 + c]) / 255.0).powf(2.2))
}

fn lagoon_caustics_world(voxel_size: f32) -> World {
    let mut table = MaterialTable::new();
    let sand = table.push(Material {
        albedo: [0.68, 0.62, 0.48],
        ..Material::named("lagoon_sand")
    });
    let roof_stone = table.push(Material {
        albedo: [0.35, 0.35, 0.35],
        ..Material::named("shadow_roof")
    });
    let water = table.push(Material {
        albedo: [0.06, 0.24, 0.30],
        ..Material::liquid(
            "lagoon_water",
            LiquidOptics {
                absorption_m: [0.22, 0.08, 0.05],
                scattering_m: 0.015,
                ior: 1.333,
                wave_scale: 1.0,
            },
        )
    });
    // `1.5 m` deep lagoon (`z_bed = 5` = `0.5 m`, `z_surf = 20` = `2.0 m`).
    // Solid stone roof at `x >= 44, z in 44..48` casts a crisp solid shadow over the right side.
    World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(move |v: [i32; 3]| {
            if v[0] >= 44 && (44..48).contains(&v[2]) {
                roof_stone
            } else if v[2] < 5 {
                sand
            } else if v[2] < 20 {
                water
            } else {
                AIR
            }
        }),
        &table,
    )
    .with_voxel_size(voxel_size)
}

/// Plan 0207 Phase 3: `water_caustics = 0.0` changes `0` pixels vs Phase 2; `water_caustics =
/// 1.0` on a sunlit `1.5 m` sand bed produces spatial caustic modulation (`p95 / p50 > 1.25`,
/// `Rich` RGB dispersion `|R - B| > 0.015` on caustic flanks) that collapses to `1.00 +- 0.01`
/// under solid or `cloud_bsm` shadow.
#[test]
fn caustics_sunlit_sand_bed_modulates_chromatic_rich_and_collapses_under_shadow() {
    let Some((device, queue)) = device() else {
        return;
    };
    let world = lagoon_caustics_world(0.10);
    let gpu = sync_world(&device, &queue, &world);

    let (w, h) = (16u32, 16u32);
    let mut frame = linear_frame(&device, &queue, w, h);
    let sky = Sky::new(
        Body::sun([0.12, 0.0, 0.99277]),
        Body::moon([0.0, 0.0, -1.0]),
    );
    frame.set_sky(Some(sky));
    let mut st = frame.settings();
    st.lighting.exposure = Exposure::Manual(0.0014);
    st.water_reflection = WaterReflection::Sky;
    st.water_foam = 0.0;
    st.water_caustics = 0.0;
    frame.apply_settings(&st);
    frame.light_mut().set_light_hooks(LightHooks {
        sky_rays_off: true,
        ..Default::default()
    });
    frame.set_liquid(&LiquidParams::wind_waves(1.4, [1.0, 0.2], 4.0));

    // Nadir camera looking straight down at the `1.5 m` sand bed; left half (`x < 40`) is
    // sunlit open lagoon, right half (`x >= 48`) is under the solid roof shadow.
    let cam = Camera {
        position: Vec3::new(34.0, 32.0, 42.0),
        yaw: 0.0,
        pitch: -FRAC_PI_2,
        vfov: 62.0_f32.to_radians(),
    };

    // 1. `water_caustics = 0.0`: zero caustic modulation and deterministic repeat.
    frame.render(&gpu, &cam, &LightSettings::at_eye());
    let rgba_off = read_rgba8(&device, &queue, frame.target());
    let mul_off = read_rgba16f(&device, &queue, liquid_mul(&frame).expect("liquid_mul"));
    frame.render(&gpu, &cam, &LightSettings::at_eye());
    let rgba_off_b = read_rgba8(&device, &queue, frame.target());
    assert_eq!(
        rgba_off, rgba_off_b,
        "water_caustics = 0.0 must be bit-identical"
    );

    let pos_buf = read_rgba32f(&device, &queue, hit_positions(&frame));
    let recs = read_all_liquid_recs(&device, &queue, &frame, (w * h) as usize);

    // 2. `Floor` (`1`-layer monochrome) with `water_caustics = 1.0`.
    st.water_caustics = 1.0;
    frame.apply_settings(&st);
    frame.render(&gpu, &cam, &LightSettings::at_eye());
    let rgba_floor = read_rgba8(&device, &queue, frame.target());
    let mul_floor = read_rgba16f(&device, &queue, liquid_mul(&frame).expect("liquid_mul"));

    // 3. `Rich` (`WaterReflection::FullTrace`, `2`-layer chromatic RGB dispersion).
    st.water_reflection = WaterReflection::FullTrace;
    frame.apply_settings(&st);
    frame.render(&gpu, &cam, &LightSettings::at_eye());
    let rgba_rich = read_rgba8(&device, &queue, frame.target());
    let mul_rich = read_rgba16f(&device, &queue, liquid_mul(&frame).expect("liquid_mul"));

    // 4. `cloud_bsm` overcast shadow over the entire lagoon (`T <= 0.25`) collapses caustics
    //    to `1.00 +- 0.01` (`liquid_mul` with `water_caustics = 0` is cloud-independent, so
    //    compare directly against `mul_off`).
    st.water_reflection = WaterReflection::Sky;
    st.clouds = CloudQuality::Low;
    st.water_caustics = 1.0;
    frame.apply_settings(&st);
    frame.set_clouds(Some(Clouds {
        coverage: 1.0,
        density: 0.006,
        base_m: 120.0,
        thickness_m: 800.0,
        cirrus_coverage: 0.0,
        ..Clouds::default()
    }));
    frame.render(&gpu, &cam, &LightSettings::at_eye());
    let mul_cloud_on = read_rgba16f(&device, &queue, liquid_mul(&frame).expect("liquid_mul"));

    let mut sunlit_floor_ratios = Vec::new();
    let mut sunlit_rich_ratios = Vec::new();
    let mut max_rich_rb_delta = 0.0_f32;
    let mut max_solid_shadow_err = 0.0_f32;
    let mut max_cloud_shadow_err = 0.0_f32;
    let mut solid_shadow_n = 0usize;
    let mut cloud_shadow_n = 0usize;

    for idx in 0..(w * h) as usize {
        let flags = recs[idx][3];
        if (flags & LIQ_PRESENT) == 0 || (flags & LIQ_FLOOR_FOUND) == 0 {
            continue;
        }
        let px_x = pos_buf[idx][0];
        let p_z = pos_buf[idx][2];
        // Ignore pixels hitting the roof itself (`p_z > 20`).
        if p_z > 20.0 {
            continue;
        }
        let l_off = luma(srgb_pixel_to_linear(&rgba_off, idx));
        let l_floor = luma(srgb_pixel_to_linear(&rgba_floor, idx));
        let l_rich = luma(srgb_pixel_to_linear(&rgba_rich, idx));
        let m_off = luma([mul_off[idx][0], mul_off[idx][1], mul_off[idx][2]]);
        let m_floor = luma([mul_floor[idx][0], mul_floor[idx][1], mul_floor[idx][2]]);

        if (14.0..=38.0).contains(&px_x) && l_off > 0.02 && m_off > 0.02 {
            sunlit_floor_ratios.push(l_floor / l_off);
            sunlit_rich_ratios.push(l_rich / l_off);
            let rgb_r = srgb_pixel_to_linear(&rgba_rich, idx);
            let rgb_f = srgb_pixel_to_linear(&rgba_floor, idx);
            // Excess R-B chromatic dispersion relative to monochrome Floor.
            let rb_delta = ((rgb_r[0] - rgb_r[2]) - (rgb_f[0] - rgb_f[2])).abs();
            max_rich_rb_delta = max_rich_rb_delta.max(rb_delta);
            // Check cloud shadow collapse on the sunlit lagoon area.
            let mc_on = luma([
                mul_cloud_on[idx][0],
                mul_cloud_on[idx][1],
                mul_cloud_on[idx][2],
            ]);
            cloud_shadow_n += 1;
            max_cloud_shadow_err = max_cloud_shadow_err.max((mc_on / m_off - 1.0).abs());
        } else if px_x >= 48.0 && m_off > 0.02 {
            solid_shadow_n += 1;
            max_solid_shadow_err = max_solid_shadow_err.max((m_floor / m_off - 1.0).abs());
        }
        let _ = (mul_rich[idx], m_floor);
    }

    assert!(
        sunlit_floor_ratios.len() >= 32,
        "expected >= 32 sunlit 1.5 m lagoon pixels, got {}",
        sunlit_floor_ratios.len()
    );
    assert!(
        solid_shadow_n >= 8 && cloud_shadow_n >= 32,
        "expected solid ({solid_shadow_n}) and cloud ({cloud_shadow_n}) shadow samples"
    );
    sunlit_floor_ratios.sort_by(f32::total_cmp);
    sunlit_rich_ratios.sort_by(f32::total_cmp);
    let floor_p50 = sunlit_floor_ratios[sunlit_floor_ratios.len() / 2];
    let floor_p95 = sunlit_floor_ratios[(sunlit_floor_ratios.len() * 95) / 100];
    let rich_p50 = sunlit_rich_ratios[sunlit_rich_ratios.len() / 2];
    let rich_p95 = sunlit_rich_ratios[(sunlit_rich_ratios.len() * 95) / 100];
    let floor_mod = floor_p95 / floor_p50.max(1e-6);
    let rich_mod = rich_p95 / rich_p50.max(1e-6);
    println!(
        "seabed caustics: sunlit_n={}, Floor p95/p50={floor_mod:.2} ({floor_p95:.3}/{floor_p50:.3}), Rich p95/p50={rich_mod:.2}, Rich |R-B|={max_rich_rb_delta:.4}, solid_shadow_err={max_solid_shadow_err:.4} (n={solid_shadow_n}), cloud_shadow_err={max_cloud_shadow_err:.4} (n={cloud_shadow_n})",
        sunlit_floor_ratios.len(),
    );
    assert!(
        floor_mod > 1.25,
        "Floor sunlit 1.5 m sand bed caustics must exceed p95/p50 > 1.25, got {floor_mod:.2}"
    );
    assert!(
        rich_mod > 1.25,
        "Rich sunlit 1.5 m sand bed caustics must exceed p95/p50 > 1.25, got {rich_mod:.2}"
    );
    assert!(
        max_rich_rb_delta > 0.015,
        "Rich chromatic caustics must exceed |R - B| > 0.015 on caustic flanks, got {max_rich_rb_delta:.4}"
    );
    assert!(
        max_solid_shadow_err <= 0.01,
        "solid shadow must collapse caustics to 1.00 +- 0.01, got err {max_solid_shadow_err:.4}"
    );
    assert!(
        max_cloud_shadow_err <= 0.01,
        "cloud_bsm shadow must collapse caustics to 1.00 +- 0.01, got err {max_cloud_shadow_err:.4}"
    );
}

/// Plan 0207 Phase 3: a submerged camera pitched `+20 deg` toward the sun renders
/// wave-modulated diagonal volumetric sun shafts (`max - min > 0.04` linear luma, `0`
/// `NaN`/`Inf`), while `water_caustics = 0.0` removes shafts completely.
#[test]
fn submerged_pitched_20_deg_renders_wave_modulated_sun_shafts() {
    let Some((device, queue)) = device() else {
        return;
    };
    let voxel_size = 0.10_f32;
    let mut table = MaterialTable::new();
    let sand = table.push(Material {
        albedo: [0.55, 0.50, 0.38],
        ..Material::named("deep_sand")
    });
    let water = table.push(Material {
        albedo: [0.10, 0.36, 0.44],
        ..Material::liquid(
            "shaft_water",
            LiquidOptics {
                absorption_m: [0.22, 0.08, 0.05],
                scattering_m: 0.06,
                ior: 1.333,
                wave_scale: 1.0,
            },
        )
    });

    // `4.0 m` deep clear basin (`z_bed = 4`, `z_surf = 44`).
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(move |v: [i32; 3]| {
            if v[2] < 4 {
                sand
            } else if v[2] < 44 {
                water
            } else {
                AIR
            }
        }),
        &table,
    )
    .with_voxel_size(voxel_size);
    let gpu = sync_world(&device, &queue, &world);

    let (w, h) = (16u32, 16u32);
    let mut frame = linear_frame(&device, &queue, w, h);
    let sky = Sky::new(
        Body::sun([0.64279, 0.0, 0.76604]),
        Body::moon([0.0, 0.0, -1.0]),
    );
    frame.set_sky(Some(sky));
    let mut st = frame.settings();
    st.lighting.exposure = Exposure::Manual(0.004);
    st.water_reflection = WaterReflection::Sky;
    st.water_foam = 0.0;
    st.water_caustics = 0.0;
    frame.apply_settings(&st);
    frame.light_mut().set_light_hooks(LightHooks {
        sky_rays_off: true,
        ..Default::default()
    });
    frame.set_liquid(&LiquidParams::wind_waves(1.2, [1.0, 0.25], 6.0));

    // Submerged `2.2 m` below `z_surf = 44`, pitched `+20 deg` toward the `+x` sun.
    let cam = Camera {
        position: Vec3::new(12.0, 32.0, 22.0),
        yaw: 0.0,
        pitch: 20.0_f32.to_radians(),
        vfov: 60.0_f32.to_radians(),
    };

    frame.render(&gpu, &cam, &LightSettings::at_eye());
    let add_off = read_rgba16f(&device, &queue, liquid_add(&frame).expect("liquid_add"));
    let recs = read_all_liquid_recs(&device, &queue, &frame, (w * h) as usize);

    for (tier_name, refl) in [
        ("Floor", WaterReflection::Sky),
        ("Rich", WaterReflection::FullTrace),
    ] {
        st.water_reflection = refl;
        st.water_caustics = 1.0;
        frame.apply_settings(&st);
        frame.render(&gpu, &cam, &LightSettings::at_eye());
        let add_on = read_rgba16f(&device, &queue, liquid_add(&frame).expect("liquid_add"));

        let mut min_delta = f32::INFINITY;
        let mut max_delta = f32::NEG_INFINITY;
        let mut non_finite = 0usize;
        let mut sub_n = 0usize;
        for idx in 0..(w * h) as usize {
            let p = add_on[idx];
            if !p.iter().all(|c| c.is_finite()) {
                non_finite += 1;
            }
            // Require `LIQ_PRESENT | LIQ_SUBMERGED`.
            let flags = recs[idx][3];
            if (flags & (65536 | (65536 * 2))) != (65536 | (65536 * 2)) {
                continue;
            }
            sub_n += 1;
            let dl = luma([
                (p[0] - add_off[idx][0]).max(0.0),
                (p[1] - add_off[idx][1]).max(0.0),
                (p[2] - add_off[idx][2]).max(0.0),
            ]);
            min_delta = min_delta.min(dl);
            max_delta = max_delta.max(dl);
        }
        let contrast = max_delta - min_delta;
        println!(
            "submerged shafts ({tier_name}): sub_n={sub_n}, min={min_delta:.4}, max={max_delta:.4}, contrast={contrast:.4}, non_finite={non_finite}"
        );
        assert_eq!(
            non_finite, 0,
            "{tier_name} shafts produced non-finite values"
        );
        assert!(
            sub_n >= 100,
            "expected >= 100 submerged pixels, got {sub_n}"
        );
        assert!(
            contrast > 0.04,
            "{tier_name} submerged +20 deg sun shafts must exceed max - min > 0.04 linear luma, got {contrast:.4}"
        );
    }
}

fn snell_cliff_world(voxel_size: f32) -> World {
    let mut table = MaterialTable::new();
    let cliff = table.push(Material {
        albedo: [0.45, 0.43, 0.40],
        ..Material::named("cliff_stone")
    });
    let water = table.push(Material {
        albedo: [0.08, 0.24, 0.30],
        ..Material::liquid(
            "snell_water",
            LiquidOptics {
                absorption_m: [0.15, 0.06, 0.04],
                scattering_m: 0.01,
                ior: 1.333,
                wave_scale: 0.0,
            },
        )
    });
    // `voxel_size = 0.50 m`: `2 x 1 x 2` chunks cover `64 m x 32 m x 64 m`, water surface at
    // `z = 20` (`10 m`), tall vertical stone cliff at `x >= 99` (`40 m` ahead of Snell exit).
    World::generate(
        ChunkExtent::new([0, 0, 0], [2, 1, 2]),
        &FnSource(move |v: [i32; 3]| {
            if v[0] >= 99 && v[2] < 120 {
                cliff
            } else if v[2] < 20 {
                water
            } else {
                AIR
            }
        }),
        &table,
    )
    .with_voxel_size(voxel_size)
}

/// Plan 0207 Phase 3: a submerged horizontal camera translation looking through Snell's
/// window at a `40 m` cliff writes FSR 2 motion vectors within `0.5 px` of virtual refracted
/// parallax (instead of the broken shallow water-surface parallax).
#[test]
fn submerged_snell_window_horizontal_pan_writes_virtual_parallax_motion() {
    let Some((device, queue)) = device() else {
        return;
    };
    let world = snell_cliff_world(0.50);
    let gpu = sync_world(&device, &queue, &world);

    let (w, h) = (32u32, 32u32);
    let mut frame = Frame::new(&device, &queue, w, h);
    frame.set_upscaler_kind(UpscalerKind::Fsr2(Fsr2Settings::default()));
    let mut st = frame.settings();
    st.scale = RenderScale::One;
    st.bloom_levels = 0;
    st.aerial = false;
    st.water_reflection = WaterReflection::Sky;
    st.water_foam = 0.0;
    st.water_caustics = 0.0;
    st.lighting = Lighting {
        lamp: false,
        filter: false,
        tone_map: ToneMap::Identity,
        exposure: Exposure::Manual(0.004),
        ..Lighting::default()
    };
    frame.apply_settings(&st);
    frame.set_sky(Some(Sky::new(
        Body::sun([0.2, 0.2, 0.959]),
        Body::moon([0.0, 0.0, -1.0]),
    )));
    frame.set_liquid(&LiquidParams::default());

    let light = LightSettings::at_eye();
    // Pitched `+55 deg` up (`35 deg` from zenith, cleanly inside the `48.6 deg` Snell cone).
    let cam0 = Camera {
        position: Vec3::new(16.0, 32.0, 16.0),
        yaw: 0.0,
        pitch: 55.0_f32.to_radians(),
        vfov: 50.0_f32.to_radians(),
    };
    let cam1 = Camera {
        position: Vec3::new(16.0, 34.0, 16.0), // +1.0 m sideways horizontal pan
        ..cam0
    };

    frame.render_once(&gpu, &cam0, &light);
    let view0 = input_views(&frame.params(&gpu, &cam0, &light))[0];

    frame.render_once(&gpu, &cam1, &light);
    let view1 = input_views(&frame.params(&gpu, &cam1, &light))[0];

    let motion_buf = read_f32_texels(
        &device,
        &queue,
        frame.fsr2().expect("FSR 2 active").motion(),
    );
    let pos_buf = read_rgba32f(&device, &queue, hit_positions(&frame));
    let rec_buf = read_rgba16u(&device, &queue, hit_records(&frame));
    let recs = read_all_liquid_recs(&device, &queue, &frame, (w * h) as usize);

    let mut checked = 0usize;
    let mut max_err_px = 0.0_f32;
    let mut max_surf_err_px = 0.0_f32;

    for y in 0..h as usize {
        for x in 0..w as usize {
            let idx = y * w as usize + x;
            let lflags = recs[idx][3];
            // Non-TIR submerged Snell's window hitting the 40 m cliff (`HIT_FOUND`).
            let is_present = (lflags & LIQ_PRESENT) != 0;
            let is_sub = (lflags & LIQ_SUBMERGED) != 0;
            let is_tir = (lflags & LIQ_TIR) != 0;
            let hit_found = (rec_buf[idx][3] & 1) != 0;
            if !is_present || !is_sub || is_tir || !hit_found {
                continue;
            }
            let t_s = f32::from_bits(recs[idx][0]);
            let t_total = pos_buf[idx][3];
            if t_s <= 0.0 || t_total <= t_s + 20.0 {
                continue;
            }
            // Compute current frame's jittered primary ray `d` and exact virtual refracted point
            // `o1 + d * (t_s + ior * (t_total - t_s))`.
            let u_pix = (x as f32 + 0.5 + view1.jitter[0]) / w as f32;
            let v_pix = (y as f32 + 0.5 + view1.jitter[1]) / h as f32;
            let sx = -view1.tan_left + (view1.tan_left + view1.tan_right) * u_pix;
            let sy = view1.tan_up - (view1.tan_up + view1.tan_down) * v_pix;
            let raw_d = [
                view1.fwd[0] + view1.right[0] * sx + view1.up[0] * sy,
                view1.fwd[1] + view1.right[1] * sx + view1.up[1] * sy,
                view1.fwd[2] + view1.right[2] * sx + view1.up[2] * sy,
            ];
            let inv_len = (raw_d[0] * raw_d[0] + raw_d[1] * raw_d[1] + raw_d[2] * raw_d[2])
                .sqrt()
                .recip();
            let d = [raw_d[0] * inv_len, raw_d[1] * inv_len, raw_d[2] * inv_len];

            let t_virt = t_s + 1.333 * (t_total - t_s);
            let p_virt = [
                view1.origin[0] + d[0] * t_virt,
                view1.origin[1] + d[1] * t_virt,
                view1.origin[2] + d[2] * t_virt,
            ];
            let Some(q_virt) = project(&view0, p_virt) else {
                continue;
            };
            let exp_px = [
                q_virt[0] as f32 - view1.jitter[0] - (x as f32 + 0.5),
                q_virt[1] as f32 - view1.jitter[1] - (y as f32 + 0.5),
            ];
            let got_px = [
                motion_buf[idx * 2] * w as f32,
                motion_buf[idx * 2 + 1] * h as f32,
            ];
            let err_px = (got_px[0] - exp_px[0]).hypot(got_px[1] - exp_px[1]);
            max_err_px = max_err_px.max(err_px);

            let p_surf = [
                view1.origin[0] + d[0] * t_s,
                view1.origin[1] + d[1] * t_s,
                view1.origin[2] + d[2] * t_s,
            ];
            if let Some(q_surf) = project(&view0, p_surf) {
                let surf_px = [
                    q_surf[0] as f32 - view1.jitter[0] - (x as f32 + 0.5),
                    q_surf[1] as f32 - view1.jitter[1] - (y as f32 + 0.5),
                ];
                max_surf_err_px =
                    max_surf_err_px.max((surf_px[0] - exp_px[0]).hypot(surf_px[1] - exp_px[1]));
            }
            checked += 1;
        }
    }

    println!(
        "Snell motion (40 m cliff, +1.0 m pan): checked={checked}, max_err_px={max_err_px:.4}, old_p_surf_err_px={max_surf_err_px:.2}"
    );
    assert!(
        checked >= 64,
        "expected >= 64 Snell's-window cliff pixels, got {checked}"
    );
    assert!(
        max_surf_err_px > 5.0,
        "test must actually exercise a large surface-vs-cliff parallax split, got {max_surf_err_px:.2} px"
    );
    assert!(
        max_err_px <= 0.5,
        "Snell's-window motion vector error must be <= 0.5 px of virtual refracted parallax, got {max_err_px:.4} px"
    );
}

fn inland_lake_world(voxel_size: f32) -> (World, u16) {
    let mut table = MaterialTable::new();
    let sand = table.push(Material {
        albedo: [0.62, 0.56, 0.42],
        ..Material::named("lake_sand")
    });
    let water = table.push(Material {
        albedo: [0.08, 0.28, 0.34],
        ..Material::liquid(
            "inland_lake",
            LiquidOptics {
                absorption_m: [0.24, 0.09, 0.05],
                scattering_m: 0.05,
                ior: 1.333,
                wave_scale: 1.0,
            },
        )
    });
    // `z_surf = 30` (`3.0 m`), `2.2 m` deep lake (`z_bed = 8`) for `x < 34`, rising along a
    // `12 deg` gentle sand shore for `x >= 34` (dry swash band `3.08..=3.22 m` at `x = 38..44`).
    let tan12 = 12.0_f32.to_radians().tan();
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(move |v: [i32; 3]| {
            if v[0] >= 34 {
                let h = 30 + ((v[0] - 34) as f32 * tan12).floor() as i32;
                if v[2] < h { sand } else { AIR }
            } else if v[2] < 8 {
                sand
            } else if v[2] < 30 {
                water
            } else {
                AIR
            }
        }),
        &table,
    )
    .with_voxel_size(voxel_size);
    (world, sand)
}

fn measure_inland_submerged_shafts(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    gpu: &GpuWorld,
    frame: &mut Frame,
    n_px: usize,
) -> (f32, usize) {
    let sub_cam = Camera {
        position: Vec3::new(12.0, 32.0, 16.0),
        yaw: 0.0,
        pitch: 20.0_f32.to_radians(),
        vfov: 60.0_f32.to_radians(),
    };
    let mut st = frame.settings();
    st.lighting.exposure = Exposure::Manual(0.004);
    st.water_foam = 0.0;
    st.water_caustics = 0.0;
    frame.apply_settings(&st);
    frame.render(gpu, &sub_cam, &LightSettings::at_eye());
    let sub_add_off = read_rgba16f(device, queue, liquid_add(frame).expect("liquid_add"));
    let sub_recs = read_all_liquid_recs(device, queue, frame, n_px);

    st.water_caustics = 1.0;
    frame.apply_settings(&st);
    frame.render(gpu, &sub_cam, &LightSettings::at_eye());
    let sub_add_on = read_rgba16f(device, queue, liquid_add(frame).expect("liquid_add"));

    let mut sub_n = 0usize;
    let mut non_finite = 0usize;
    let mut min_dl = f32::INFINITY;
    let mut max_dl = f32::NEG_INFINITY;
    for idx in 0..n_px {
        let p = sub_add_on[idx];
        if !p.iter().all(|c| c.is_finite()) {
            non_finite += 1;
        }
        if (sub_recs[idx][3] & (LIQ_PRESENT | LIQ_SUBMERGED)) != (LIQ_PRESENT | LIQ_SUBMERGED) {
            continue;
        }
        sub_n += 1;
        let dl = luma([
            (p[0] - sub_add_off[idx][0]).max(0.0),
            (p[1] - sub_add_off[idx][1]).max(0.0),
            (p[2] - sub_add_off[idx][2]).max(0.0),
        ]);
        min_dl = min_dl.min(dl);
        max_dl = max_dl.max(dl);
    }
    assert_eq!(non_finite, 0, "submerged shafts must produce 0 NaN/Inf");
    (max_dl - min_dl, sub_n)
}

/// Plan 0207 Phase 5: on an inland lake shoreline (`water_foam = 0.0`, `water_caustics = 1.0`,
/// matching `--source ruins` default), gentle-slope dry-shore swash and shallow shore surf foam
/// add `0` foam lift while sunlit shallow seabed caustics and submerged wave-focused sunbeams
/// remain active.
#[test]
fn inland_lake_zero_foam_keeps_shore_clean_and_caustics_sunbeams_active() {
    let Some((device, queue)) = device() else {
        return;
    };
    let voxel_size = 0.10_f32;
    let (world, sand) = inland_lake_world(voxel_size);
    let gpu = sync_world(&device, &queue, &world);

    let (w, h) = (16u32, 16u32);
    let mut frame = linear_frame(&device, &queue, w, h);
    let sky = Sky::new(
        Body::sun([0.50, 0.12, 0.85767]),
        Body::moon([0.0, 0.0, -1.0]),
    );
    frame.set_sky(Some(sky));
    let mut st = frame.settings();
    st.lighting.exposure = Exposure::Manual(0.0014);
    st.water_reflection = WaterReflection::Sky;
    st.water_foam = 0.0;
    st.water_caustics = 0.0;
    frame.apply_settings(&st);
    frame.light_mut().set_light_hooks(LightHooks {
        sky_rays_off: true,
        ..Default::default()
    });
    let t_crest = FRAC_PI_2 / 1.6_f32;
    frame.set_liquid(&LiquidParams::wind_waves(t_crest, [1.0, 0.2], 5.0));

    let shore_cam = Camera {
        position: Vec3::new(16.0, 32.0, 44.0),
        yaw: 0.0,
        pitch: -32.0_f32.to_radians(),
        vfov: 56.0_f32.to_radians(),
    };
    frame.render(&gpu, &shore_cam, &LightSettings::at_eye());
    let shore_base = read_rgba8(&device, &queue, frame.target());
    let shore_add_base = read_rgba16f(&device, &queue, liquid_add(&frame).expect("liquid_add"));
    let shore_pos = read_rgba32f(&device, &queue, hit_positions(&frame));
    let shore_rec = read_rgba16u(&device, &queue, hit_records(&frame));
    let shore_lrec = read_all_liquid_recs(&device, &queue, &frame, (w * h) as usize);

    st.water_caustics = 1.0;
    frame.apply_settings(&st);
    frame.render(&gpu, &shore_cam, &LightSettings::at_eye());
    let shore_inland = read_rgba8(&device, &queue, frame.target());
    let shore_add_inland = read_rgba16f(&device, &queue, liquid_add(&frame).expect("liquid_add"));
    let shore_mul_inland = read_rgba16f(&device, &queue, liquid_mul(&frame).expect("liquid_mul"));

    st.water_foam = 1.0;
    frame.apply_settings(&st);
    frame.render(&gpu, &shore_cam, &LightSettings::at_eye());
    let shore_sea = read_rgba8(&device, &queue, frame.target());
    let shore_add_sea = read_rgba16f(&device, &queue, liquid_add(&frame).expect("liquid_add"));

    let (mut dry_n, mut dry_changed, mut dry_base, mut dry_sea) =
        (0usize, 0usize, 0.0_f32, 0.0_f32);
    let (mut water_n, mut max_inland_delta, mut sea_lift) = (0usize, 0.0_f32, 0.0_f32);
    let mut caustic_muls = Vec::new();
    for idx in 0..(w * h) as usize {
        let [nx_u, ny_u, mat, flags] = shore_rec[idx];
        let lflags = shore_lrec[idx][3];
        if (lflags & LIQ_PRESENT) == 0 && (flags & 1) != 0 {
            let n = decode_octa16_u32(u32::from(nx_u) | (u32::from(ny_u) << 16));
            let z_m = shore_pos[idx][2] * voxel_size;
            if mat == sand && n[2] > 0.95 && (3.08..=3.24).contains(&z_m) {
                dry_n += 1;
                dry_changed += usize::from(
                    shore_inland[idx * 4..idx * 4 + 4] != shore_base[idx * 4..idx * 4 + 4],
                );
                dry_base += luma(srgb_pixel_to_linear(&shore_base, idx));
                dry_sea += luma(srgb_pixel_to_linear(&shore_sea, idx));
            }
        } else if (lflags & LIQ_PRESENT) != 0 {
            water_n += 1;
            let a0 = luma([
                shore_add_base[idx][0],
                shore_add_base[idx][1],
                shore_add_base[idx][2],
            ]);
            let a1 = luma([
                shore_add_inland[idx][0],
                shore_add_inland[idx][1],
                shore_add_inland[idx][2],
            ]);
            let a2 = luma([
                shore_add_sea[idx][0],
                shore_add_sea[idx][1],
                shore_add_sea[idx][2],
            ]);
            max_inland_delta = max_inland_delta.max((a1 - a0).abs());
            if shore_pos[idx][0] >= 26.0 {
                sea_lift = sea_lift.max(a2 - a0);
            }
            if (lflags & LIQ_FLOOR_FOUND) != 0 {
                caustic_muls.push(luma([
                    shore_mul_inland[idx][0],
                    shore_mul_inland[idx][1],
                    shore_mul_inland[idx][2],
                ]));
            }
        }
    }

    assert!(
        dry_n >= 12,
        "expected >= 12 gentle dry-shore pixels, got {dry_n}"
    );
    assert_eq!(
        dry_changed, 0,
        "inland lake must add 0 dry-shore swash changes ({dry_changed}/{dry_n})"
    );
    let sea_dry_ratio = dry_sea / dry_base.max(1e-6);
    assert!(
        sea_dry_ratio > 1.15,
        "open-sea control dry swash {sea_dry_ratio:.3}x <= 1.15x"
    );
    assert!(
        water_n >= 24 && max_inland_delta < 1e-4,
        "inland shore water must add 0 surf lift (water_n={water_n}, max_delta={max_inland_delta:.6})"
    );
    assert!(
        sea_lift > 0.02,
        "open-sea shore control surf lift {sea_lift:.4} <= 0.02"
    );
    caustic_muls.sort_by(f32::total_cmp);
    let c_ratio = caustic_muls[(caustic_muls.len() * 95) / 100]
        / caustic_muls[caustic_muls.len() / 2].max(1e-6);
    assert!(
        caustic_muls.len() >= 20 && c_ratio > 1.25,
        "inland lake must keep seabed caustics active (n={}, p95/p50={c_ratio:.3})",
        caustic_muls.len()
    );

    let (shaft_contrast, sub_n) =
        measure_inland_submerged_shafts(&device, &queue, &gpu, &mut frame, (w * h) as usize);
    println!(
        "Inland lake (water_foam=0, caustics=1): dry_changed={dry_changed}/{dry_n}, sea_dry={sea_dry_ratio:.3}x, surf_add_delta={max_inland_delta:.6}, caustics_p95/p50={c_ratio:.3}, sub_shafts={shaft_contrast:.4} (n={sub_n})"
    );
    assert!(sub_n >= 64, "expected >= 64 submerged pixels, got {sub_n}");
    assert!(
        shaft_contrast > 0.04,
        "inland lake must keep submerged sunbeams > 0.04, got {shaft_contrast:.4}"
    );
}
