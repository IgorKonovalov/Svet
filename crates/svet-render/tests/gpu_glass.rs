//! Dielectric exterior stained-glass reflectance (`hit.wgsl::glass_reflected`, ADR-0121) and
//! roofed interior `store_read.wgsl::store_sky_fallback` de-banding (`Plan 0224 Phase 1`).

mod support;

use std::sync::Arc;
use support::device;
use svet_render::test_support::FrameSetters;
use svet_render::{
    BakeSettings, Camera, Frame, GpuWorld, GpuWorldConfig, Light, LightSettings, MirrorWindow,
    bake::BakeProbe,
    exposure::{AutoExposure, Exposure},
    glam::Vec3,
    settings::{LightHooks, Lighting, LookSettings, ToneMap},
    sky::{Body, SUN_ANGULAR_RADIUS, Sky},
    wgpu,
};
use svet_world::*;

const LIMESTONE: MaterialId = 1;
const LEAD_CAME: MaterialId = 2;
const RUBY_GLASS: MaterialId = 3;
const COBALT_GLASS: MaterialId = 4;
const GOLD_GLASS: MaterialId = 5;

fn cathedral_glass_table() -> MaterialTable {
    let mut t = MaterialTable::new();
    assert_eq!(
        t.push(Material {
            albedo: [0.72, 0.66, 0.54],
            roughness: 0.85,
            ..Material::named("limestone")
        }),
        LIMESTONE
    );
    assert_eq!(
        t.push(Material {
            albedo: [0.11, 0.11, 0.12],
            roughness: 0.60,
            ..Material::named("lead-came")
        }),
        LEAD_CAME
    );
    assert_eq!(
        t.push(Material {
            albedo: [0.92, 0.08, 0.12],
            flags: MaterialFlags::TRANSLUCENT,
            opacity: 0.68,
            ..Material::named("ruby-glass")
        }),
        RUBY_GLASS
    );
    assert_eq!(
        t.push(Material {
            albedo: [0.08, 0.22, 0.94],
            flags: MaterialFlags::TRANSLUCENT,
            opacity: 0.68,
            ..Material::named("cobalt-glass")
        }),
        COBALT_GLASS
    );
    assert_eq!(
        t.push(Material {
            albedo: [0.95, 0.78, 0.14],
            flags: MaterialFlags::TRANSLUCENT,
            opacity: 0.65,
            ..Material::named("gold-glass")
        }),
        GOLD_GLASS
    );
    t
}

fn sync_fixed_world(device: &wgpu::Device, queue: &wgpu::Queue, world: &World) -> GpuWorld {
    let cfg = GpuWorldConfig {
        budget_bytes: 16 << 20,
        ..GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()))
    };
    let mut gpu = GpuWorld::with_config(device, queue, cfg);
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    gpu.sync(world, &mut enc).expect("sync world");
    queue.submit([enc.finish()]);
    gpu
}

fn afternoon_west_sky(altitude_zero_z: f32) -> Sky {
    let sun_dir = Vec3::new(-0.80, -0.28, 0.52).normalize().to_array();
    Sky {
        altitude_zero_z,
        ..Sky::new(
            Body {
                direction: sun_dir,
                illuminance: [10.0, 9.4, 8.6],
                angular_radius: SUN_ANGULAR_RADIUS,
            },
            Body {
                direction: [0.0, 0.0, -1.0],
                illuminance: [0.0; 3],
                angular_radius: SUN_ANGULAR_RADIUS,
            },
        )
    }
}

fn srgb_luma(px: &[u8]) -> f32 {
    0.2126 * f32::from(px[0]) + 0.7152 * f32::from(px[1]) + 0.0722 * f32::from(px[2])
}

fn linear_luma(px: &[u8]) -> f32 {
    let lin = |u: u8| (f32::from(u) / 255.0).powf(2.2);
    0.2126 * lin(px[0]) + 0.7152 * lin(px[1]) + 0.0722 * lin(px[2])
}

fn glazed_west_hall_world() -> World {
    World::generate(
        ChunkExtent::new([0, 0, 0], [2, 1, 1]),
        &FnSource(|v: [i32; 3]| {
            let [x, y, z] = v;
            if z < 2 {
                return LIMESTONE;
            }
            if !(24..=118).contains(&x) || !(8..=55).contains(&y) || !(8..=55).contains(&z) {
                return AIR;
            }
            let on_shell =
                (24..=25).contains(&x) || x >= 117 || y <= 9 || y >= 54 || z <= 9 || z >= 54;
            if !on_shell {
                return AIR;
            }
            if (24..=25).contains(&x) && (20..=43).contains(&y) && (18..=45).contains(&z) {
                if y == 31 || z == 31 {
                    return LIMESTONE;
                }
                if (y - 20) % 6 == 0 || (z - 18) % 7 == 0 {
                    return LEAD_CAME;
                }
                return match ((y / 3) + (z / 3)).rem_euclid(3) {
                    0 => RUBY_GLASS,
                    1 => COBALT_GLASS,
                    _ => GOLD_GLASS,
                };
            }
            LIMESTONE
        }),
        &cathedral_glass_table(),
    )
}

fn sample_glass_vs_wall(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &Frame,
    px_count: usize,
    wall_x: f32,
) -> ((f32, f32, usize), (f32, f32, usize)) {
    let rgba = svet_render::debug::read_rgba8(device, queue, frame.target());
    let pos =
        svet_render::debug::read_rgba32f(device, queue, svet_render::debug::hit_positions(frame));
    let info =
        svet_render::debug::read_rgba16u(device, queue, svet_render::debug::hit_records(frame));

    let (mut g_srgb, mut g_lin, mut g_n) = (0.0f32, 0.0f32, 0usize);
    let (mut w_srgb, mut w_lin, mut w_n) = (0.0f32, 0.0f32, 0usize);
    for i in 0..px_count {
        let flags = info[i][3];
        let found = (flags & 1) != 0;
        let translucent = (flags & 4) != 0;
        let px = &rgba[i * 4..i * 4 + 4];
        if translucent {
            g_srgb += srgb_luma(px);
            g_lin += linear_luma(px);
            g_n += 1;
        } else if found
            && info[i][2] == LIMESTONE
            && (pos[i][0] - wall_x).abs() < 1.5
            && pos[i][2] > 10.0
        {
            w_srgb += srgb_luma(px);
            w_lin += linear_luma(px);
            w_n += 1;
        }
    }
    ((g_srgb, g_lin, g_n), (w_srgb, w_lin, w_n))
}

/// Plan 0224 Phase 1 Done-when (a): sunlit exterior stained-glass panes over a dark enclosed
/// cathedral hall render `< 0.22 * adjacent_sunlit_limestone_luma` (dark dielectric charcoal-slate
/// without rainbow-sticker blowout), while interior views looking outward through the same sunlit
/// panes render `> 3.5x` surrounding shadowed interior wall luminance.
#[test]
fn sunlit_exterior_stained_glass_is_dark_dielectric_slate_and_glows_from_inside() {
    let Some((device, queue)) = device() else {
        return;
    };
    let world = glazed_west_hall_world();
    let gpu = sync_fixed_world(&device, &queue, &world);
    let (w, h) = (64u32, 48u32);
    let px_count = (w * h) as usize;
    let mut frame = Frame::new(&device, &queue, w, h);
    frame.set_look(LookSettings {
        translucent_layers: 4,
        ..LookSettings::default()
    });
    frame.set_lighting(Lighting {
        lamp: false,
        filter: false,
        exposure: Exposure::Auto(AutoExposure::instant()),
        tone_map: ToneMap::Aces,
        ..Lighting::default()
    });
    frame.light_mut().set_light_hooks(LightHooks {
        sky_rays_off: true,
        ..Default::default()
    });
    frame.set_sky(Some(afternoon_west_sky(2.0)));

    // 1. Sunlit exterior West Front view (`x = 2.5 -> +x`).
    let ext_cam = Camera {
        position: Vec3::new(2.5, 31.5, 31.5),
        yaw: 0.0,
        pitch: 0.0,
        vfov: 1.05,
    };
    frame.reset_history();
    frame.reset_exposure();
    for _ in 0..3 {
        frame.render_once(&gpu, &ext_cam, &LightSettings::default());
    }
    let ((g_srgb, g_lin, g_n), (st_srgb, st_lin, st_n)) =
        sample_glass_vs_wall(&device, &queue, &frame, px_count, 24.0);
    assert!(
        g_n >= 120 && st_n >= 200,
        "exterior rig missed glass ({g_n}) or adjacent sunlit limestone ({st_n})"
    );
    let (ext_glass_srgb, ext_stone_srgb) = (g_srgb / g_n as f32, st_srgb / st_n as f32);
    let (ext_glass_lin, ext_stone_lin) = (g_lin / g_n as f32, st_lin / st_n as f32);
    println!(
        "gpu_glass exterior: glass/stone srgb={:.3}x ({ext_glass_srgb:.2}/{ext_stone_srgb:.2}), lin={:.3}x ({ext_glass_lin:.4}/{ext_stone_lin:.4})",
        ext_glass_srgb / ext_stone_srgb,
        ext_glass_lin / ext_stone_lin,
    );
    assert!(
        ext_glass_lin < 0.22 * ext_stone_lin && ext_glass_srgb < 0.22 * ext_stone_srgb,
        "sunlit exterior stained glass blew out above 0.22x limestone (srgb: {ext_glass_srgb:.2}/{ext_stone_srgb:.2}; lin: {ext_glass_lin:.4}/{ext_stone_lin:.4})"
    );
    assert!(
        ext_glass_srgb > 4.0,
        "sunlit exterior stained glass lost dielectric sky Fresnel sheen (srgb={ext_glass_srgb:.2})"
    );

    // 2. Interior view looking outward (`-x`) through the same sunlit panes.
    frame.set_lights(&[Light {
        color: [0.025, 0.018, 0.011],
        flags: Light::ON,
        ..Light::point([58.5, 31.5, 31.5], 2_400.0)
    }]);
    let int_cam = Camera {
        position: Vec3::new(56.5, 31.5, 31.5),
        yaw: std::f32::consts::PI,
        pitch: 0.0,
        vfov: 1.05,
    };
    frame.reset_history();
    frame.reset_exposure();
    for _ in 0..3 {
        frame.render_once(&gpu, &int_cam, &LightSettings::default());
    }
    let ((ig_srgb, ig_lin, ig_n), (iw_srgb, iw_lin, iw_n)) =
        sample_glass_vs_wall(&device, &queue, &frame, px_count, 26.0);
    assert!(
        ig_n >= 100 && iw_n >= 150,
        "interior rig missed glass ({ig_n}) or shadowed interior wall ({iw_n})"
    );
    let (mean_ig_lin, mean_iw_lin) = (ig_lin / ig_n as f32, iw_lin / iw_n as f32);
    let (mean_ig_srgb, mean_iw_srgb) = (ig_srgb / ig_n as f32, iw_srgb / iw_n as f32);
    println!(
        "gpu_glass interior: glass/wall lin={:.2}x ({mean_ig_lin:.4}/{mean_iw_lin:.4}), srgb={mean_ig_srgb:.2}/{mean_iw_srgb:.2}",
        mean_ig_lin / mean_iw_lin.max(1e-6),
    );
    assert!(
        mean_ig_lin > 3.5 * mean_iw_lin,
        "interior sunlit stained glass failed > 3.5x shadowed wall luminance (lin: {mean_ig_lin:.4}/{mean_iw_lin:.4}; srgb: {mean_ig_srgb:.2}/{mean_iw_srgb:.2})"
    );
}

fn two_chunk_gallery_world() -> World {
    World::generate(
        ChunkExtent::new([0, 0, 0], [2, 1, 2]),
        &FnSource(|v: [i32; 3]| {
            let [x, y, z] = v;
            if z < 8 {
                return LIMESTONE;
            }
            if !(6..=121).contains(&x) || !(6..=46).contains(&y) || !(8..=86).contains(&z) {
                return AIR;
            }
            if x <= 8 || x >= 119 || y <= 8 || y >= 44 || z >= 84 {
                LIMESTONE
            } else {
                AIR
            }
        }),
        &cathedral_glass_table(),
    )
}

/// Plan 0224 Phase 1 Done-when (b): on a summary-only / unbaked enclosed nave gallery wall whose
/// `64^3` chunk touches an exterior roof/terrace face (`[0, 0, 0]`) adjacent to a chunk whose
/// `64^3` volume has no exterior face (`[1, 0, 0]`), `store_sky_fallback` chunk-boundary step
/// contrast across `x = 64` drops `< 1.15x` (`0` bright `64`-voxel grey bands).
#[test]
fn roofed_interior_gallery_wall_has_no_64_voxel_summary_chunk_band() {
    let Some((device, queue)) = device() else {
        return;
    };
    let world = two_chunk_gallery_world();
    let mut gpu = sync_fixed_world(&device, &queue, &world);
    let (w, h) = (80u32, 45u32);
    let mut frame = Frame::new(&device, &queue, w, h);
    frame.set_lighting(Lighting {
        lamp: false,
        filter: false,
        exposure: Exposure::Manual(0.25),
        tone_map: ToneMap::Identity,
        ..Lighting::default()
    });
    frame.light_mut().set_light_hooks(LightHooks {
        sky_rays_off: true,
        ..Default::default()
    });
    frame.set_sky(Some(Sky {
        altitude_zero_z: 8.0,
        ..Sky::uniform(1.0)
    }));
    frame.set_lights(&[Light {
        color: [0.18, 0.16, 0.13],
        flags: Light::ON,
        ..Light::point([64.0, 20.0, 36.0], 8_000.0)
    }]);

    let bake_settings = BakeSettings {
        brick_samples: 64,
        round: 64,
        probe: BakeProbe {
            filter: Some(Arc::new(|v: [i32; 3], _f: u8| v[0] < 60 && v[1] <= 7)),
            ..Default::default()
        },
        ..Default::default()
    };
    frame
        .light_mut()
        .bake_until(
            &mut gpu,
            &world,
            ChunkExtent::new([0, 0, 0], [1, 1, 2]),
            &bake_settings,
            &mut |_| {},
        )
        .expect("summary-only exterior bake");

    let c0_block = frame
        .light()
        .store()
        .block_words(ChunkCoord([0, 0, 0]))
        .expect("chunk [0,0,0] has exterior summary block");
    let at = svet_render::internals::SUMMARY_AT as usize;
    let bw = svet_render::internals::BRICK_WORDS;
    let c0_south_vis = svet_render::internals::record_visibility(&c0_block[at..at + bw], 2)
        .expect("chunk [0,0,0] summary must hold -y exterior sky visibility");
    assert!(
        c0_south_vis > 0.25,
        "rig fault: chunk [0,0,0] exterior -y summary too dim ({c0_south_vis:.4})"
    );
    assert!(
        frame
            .light()
            .store()
            .block_words(ChunkCoord([1, 0, 0]))
            .is_none(),
        "rig fault: chunk [1,0,0] should have no exterior y>=54 bricks"
    );

    let cam = Camera {
        position: Vec3::new(64.0, 14.0, 36.0),
        yaw: std::f32::consts::FRAC_PI_2,
        pitch: 0.0,
        vfov: 0.85,
    };
    frame.reset_history();
    frame.render_once(&gpu, &cam, &LightSettings::default());
    let rgba = svet_render::debug::read_rgba8(&device, &queue, frame.target());
    let pos = svet_render::debug::read_rgba32f(
        &device,
        &queue,
        svet_render::debug::hit_positions(&frame),
    );
    let info =
        svet_render::debug::read_rgba16u(&device, &queue, svet_render::debug::hit_records(&frame));

    let (mut left_sum, mut left_n, mut right_sum, mut right_n) = (0.0f32, 0usize, 0.0f32, 0usize);
    for i in 0..(w * h) as usize {
        let found = (info[i][3] & 1) != 0;
        let p = pos[i];
        if !found || (p[1] - 44.0).abs() > 0.5 || !(24.0..48.0).contains(&p[2]) {
            continue;
        }
        let luma = linear_luma(&rgba[i * 4..i * 4 + 4]);
        if (50.0..63.5).contains(&p[0]) {
            left_sum += luma;
            left_n += 1;
        } else if (64.5..78.0).contains(&p[0]) {
            right_sum += luma;
            right_n += 1;
        }
    }
    assert!(
        left_n >= 60 && right_n >= 60,
        "gallery wall ROI missed chunk seam pixels (left={left_n}, right={right_n})"
    );
    let left_mean = left_sum / left_n as f32;
    let right_mean = right_sum / right_n as f32;
    assert!(
        left_mean > 0.03 && left_mean < 0.80 && right_mean > 0.03 && right_mean < 0.80,
        "gallery wall ROI saturated or went dark (left={left_mean:.5}, right={right_mean:.5})"
    );
    let step_contrast = left_mean.max(right_mean) / left_mean.min(right_mean).max(1e-6);
    println!(
        "gpu_glass gallery seam: c0_south_vis={c0_south_vis:.4}, left={left_mean:.5} ({left_n}), right={right_mean:.5} ({right_n}), contrast={step_contrast:.3}x"
    );
    assert!(
        step_contrast < 1.15,
        "interior gallery wall leaked 64-voxel exterior summary band across x=64 (left={left_mean:.5}, right={right_mean:.5}, contrast={step_contrast:.3}x)"
    );
}
