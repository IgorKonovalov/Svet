//! Plan 0224 GPU optical, daytime vault-bounce and evening architectural-uplight checks on
//! `5 cm` Notre-Dame geometry (`apps/flythrough/tests/gpu_notre_dame.rs` submodule).

use super::{OUT_H, OUT_W};
use svet_render::test_support::FrameSetters;
use svet_render::{BakeSettings, Frame, GpuWorld, LightSettings, wgpu};
use svet_world::{ChunkExtent, World};

pub(super) fn srgb_luma(px: &[u8]) -> f32 {
    0.2126 * f32::from(px[0]) + 0.7152 * f32::from(px[1]) + 0.0722 * f32::from(px[2])
}

pub(super) fn lin_luma(px: &[u8]) -> f32 {
    let lin = |u: u8| (f32::from(u) / 255.0).powf(2.2);
    0.2126 * lin(px[0]) + 0.7152 * lin(px[1]) + 0.0722 * lin(px[2])
}

fn verify_exterior_lancet_dielectric_darkness(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &mut Frame,
    gpu: &GpuWorld,
) {
    let center = |v: [i32; 3]| v.map(|c| c as f32 + 0.5);
    let [iw, ih] = frame.internal_size();
    let sx = (OUT_W / iw.max(1)).max(1) as usize;
    let sy = (OUT_H / ih.max(1)).max(1) as usize;

    // Disable live open-boundary sky rays on this bounded `[x < 640, |y| < 256]` West Front
    // slice and angle across the central `12.9 m` West Rose into the enclosed North Nave wall so
    // transmitted rays terminate on dark interior stone rather than exiting sliced chunk borders.
    frame
        .light_mut()
        .set_light_hooks(svet_render::settings::LightHooks {
            sky_rays_off: true,
            ..Default::default()
        });
    let ext_glass_cam =
        flythrough::camera_looking_at(center([-125, -48, 468]), center([22, 16, 498]));
    frame.reset_history();
    frame.reset_exposure();
    for _ in 0..2 {
        frame.render_once(gpu, &ext_glass_cam, &LightSettings::default());
    }
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let ext_rgba = svet_render::debug::read_rgba8(device, queue, frame.target());
    let ext_pos =
        svet_render::debug::read_rgba32f(device, queue, svet_render::debug::hit_positions(frame));
    let ext_info =
        svet_render::debug::read_rgba16u(device, queue, svet_render::debug::hit_records(frame));

    let is_trans = |ix: usize, iy: usize| (ext_info[iy * iw as usize + ix][3] & 4) != 0;
    let (mut g_srgb, mut g_lin, mut g_n) = (0.0f32, 0.0f32, 0usize);
    let (mut st_srgb, mut st_lin, mut st_n) = (0.0f32, 0.0f32, 0usize);
    for iy in 1..ih as usize - 1 {
        for ix in 1..iw as usize - 1 {
            let hi = iy * iw as usize + ix;
            let found = (ext_info[hi][3] & 1) != 0;
            let p = ext_pos[hi];
            let ox = (ix * sx + sx / 2).min(OUT_W as usize - 1);
            let oy = (iy * sy + sy / 2).min(OUT_H as usize - 1);
            let px = &ext_rgba[(oy * OUT_W as usize + ox) * 4..][..4];
            if is_trans(ix, iy)
                && is_trans(ix - 1, iy)
                && is_trans(ix + 1, iy)
                && is_trans(ix, iy - 1)
                && is_trans(ix, iy + 1)
            {
                g_srgb += srgb_luma(px);
                g_lin += lin_luma(px);
                g_n += 1;
            } else if found
                && !is_trans(ix, iy)
                && !is_trans(ix - 1, iy)
                && !is_trans(ix + 1, iy)
                && p[0] < 20.0
                && p[1].abs() < 165.0
                && (380.0..600.0).contains(&p[2])
            {
                st_srgb += srgb_luma(px);
                st_lin += lin_luma(px);
                st_n += 1;
            }
        }
    }
    assert!(
        g_n >= 20 && st_n >= 80,
        "exterior West lancet view missed glass ({g_n}) or sunlit limestone ({st_n})"
    );
    let (mg_srgb, mst_srgb) = (g_srgb / g_n as f32, st_srgb / st_n as f32);
    let (mg_lin, mst_lin) = (g_lin / g_n as f32, st_lin / st_n as f32);
    println!(
        "notre-dame exterior West Rose: glass/stone srgb={:.3}x ({mg_srgb:.2}/{mst_srgb:.2}), lin={:.3}x ({mg_lin:.4}/{mst_lin:.4})",
        mg_srgb / mst_srgb,
        mg_lin / mst_lin,
    );
    assert!(
        mg_lin < 0.22 * mst_lin && mg_srgb < 0.22 * mst_srgb,
        "sunlit West Front stained glass exceeded 0.22x limestone luma (srgb: {mg_srgb:.2}/{mst_srgb:.2}; lin: {mg_lin:.4}/{mst_lin:.4})"
    );
}

fn verify_interior_west_rose_backlit_glow(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &mut Frame,
    gpu: &GpuWorld,
) {
    let center = |v: [i32; 3]| v.map(|c| c as f32 + 0.5);
    let [iw, ih] = frame.internal_size();
    let sx = (OUT_W / iw.max(1)).max(1) as usize;
    let sy = (OUT_H / ih.max(1)).max(1) as usize;

    frame.set_lights(&flythrough::notre_dame::interior_lights(0.55));
    frame
        .light_mut()
        .set_light_hooks(svet_render::settings::LightHooks {
            sky_rays_off: true,
            ..Default::default()
        });
    let int_rose_cam = flythrough::camera_looking_at(center([170, 0, 460]), center([18, 0, 490]));
    frame.reset_history();
    frame.reset_exposure();
    for _ in 0..2 {
        frame.render_once(gpu, &int_rose_cam, &LightSettings::default());
    }
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let ir_rgba = svet_render::debug::read_rgba8(device, queue, frame.target());
    let ir_pos =
        svet_render::debug::read_rgba32f(device, queue, svet_render::debug::hit_positions(frame));
    let ir_info =
        svet_render::debug::read_rgba16u(device, queue, svet_render::debug::hit_records(frame));

    let ir_trans = |ix: usize, iy: usize| (ir_info[iy * iw as usize + ix][3] & 4) != 0;
    let (mut ig_lin, mut ig_n, mut iw_lin, mut iw_n) = (0.0f32, 0usize, 0.0f32, 0usize);
    for iy in 1..ih as usize - 1 {
        for ix in 1..iw as usize - 1 {
            let hi = iy * iw as usize + ix;
            let found = (ir_info[hi][3] & 1) != 0;
            let p = ir_pos[hi];
            let ox = (ix * sx + sx / 2).min(OUT_W as usize - 1);
            let oy = (iy * sy + sy / 2).min(OUT_H as usize - 1);
            let px = &ir_rgba[(oy * OUT_W as usize + ox) * 4..][..4];
            if ir_trans(ix, iy) {
                ig_lin += lin_luma(px);
                ig_n += 1;
            } else if found
                && !ir_trans(ix - 1, iy)
                && !ir_trans(ix + 1, iy)
                && (22.0..95.0).contains(&p[0])
                && (340.0..610.0).contains(&p[2])
            {
                iw_lin += lin_luma(px);
                iw_n += 1;
            }
        }
    }
    assert!(
        ig_n >= 40 && iw_n >= 80,
        "interior West Rose view missed glass ({ig_n}) or shadowed interior wall ({iw_n})"
    );
    let (mig_lin, miw_lin) = (ig_lin / ig_n as f32, iw_lin / iw_n as f32);
    println!(
        "notre-dame interior West Rose: glass/wall lin={:.2}x ({mig_lin:.4}/{miw_lin:.4})",
        mig_lin / miw_lin.max(1e-6),
    );
    assert!(
        mig_lin > 3.5 * miw_lin,
        "interior West Rose failed > 3.5x shadowed wall luminance (lin: {mig_lin:.4}/{miw_lin:.4})"
    );
}

fn verify_tribune_gallery_seam_debanding(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &mut Frame,
    gpu: &mut GpuWorld,
    world: &World,
) {
    let center = |v: [i32; 3]| v.map(|c| c as f32 + 0.5);
    let [iw, ih] = frame.internal_size();
    let sx = (OUT_W / iw.max(1)).max(1) as usize;
    let sy = (OUT_H / ih.max(1)).max(1) as usize;

    // `x = 576` (`9 * 64`) is both a `64`-voxel chunk boundary (`[8, 2, 6]` vs `[9, 2, 6]`)
    // and a mirror-symmetric Nave pier centerline (`PIER_XS[3]`, flanked by 140-voxel Bays 3 & 4).
    frame
        .light_mut()
        .bake_until(
            gpu,
            world,
            ChunkExtent::new([8, 2, 6], [9, 3, 7]),
            &BakeSettings {
                brick_samples: 16,
                round: 16,
                probe: svet_render::bake::BakeProbe {
                    filter: Some(std::sync::Arc::new(|v: [i32; 3], _f: u8| v[2] >= 426)),
                    ..Default::default()
                },
                ..BakeSettings::default()
            },
            &mut |_| {},
        )
        .expect("tribune roof summary bake");
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    frame.set_lights(&[svet_render::Light {
        color: [0.30, 0.27, 0.22],
        flags: svet_render::Light::ON,
        ..svet_render::Light::point([576.0, 182.0, 340.0], 16_000.0)
    }]);
    let seam_cam = flythrough::camera_looking_at(center([576, 210, 360]), center([576, 140, 396]));
    frame.reset_history();
    frame.reset_exposure();
    for _ in 0..2 {
        frame.render_once(gpu, &seam_cam, &LightSettings::default());
    }
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let sm_rgba = svet_render::debug::read_rgba8(device, queue, frame.target());
    let sm_pos =
        svet_render::debug::read_rgba32f(device, queue, svet_render::debug::hit_positions(frame));
    let sm_info =
        svet_render::debug::read_rgba16u(device, queue, svet_render::debug::hit_records(frame));

    let (mut c8_sum, mut c8_n, mut c9_sum, mut c9_n) = (0.0f32, 0usize, 0.0f32, 0usize);
    for iy in 0..ih as usize {
        for ix in 0..iw as usize {
            let hi = iy * iw as usize + ix;
            if (sm_info[hi][3] & 1) == 0 || (sm_info[hi][3] & 4) != 0 {
                continue;
            }
            let p = sm_pos[hi];
            if !(144.0..192.0).contains(&p[1]) || !(384.0..418.0).contains(&p[2]) {
                continue;
            }
            let ox = (ix * sx + sx / 2).min(OUT_W as usize - 1);
            let oy = (iy * sy + sy / 2).min(OUT_H as usize - 1);
            let l = lin_luma(&sm_rgba[(oy * OUT_W as usize + ox) * 4..][..4]);
            if (548.0..575.0).contains(&p[0]) {
                c8_sum += l;
                c8_n += 1;
            } else if (577.0..604.0).contains(&p[0]) {
                c9_sum += l;
                c9_n += 1;
            }
        }
    }
    assert!(
        c8_n >= 20 && c9_n >= 20,
        "tribune gallery wall seam ROI missed pixels (c8={c8_n}, c9={c9_n})"
    );
    let (m8, m9) = (c8_sum / c8_n as f32, c9_sum / c9_n as f32);
    let contrast = m8.max(m9) / m8.min(m9).max(1e-6);
    println!(
        "notre-dame tribune gallery seam x=576: c8={m8:.5} ({c8_n}), c9={m9:.5} ({c9_n}), contrast={contrast:.3}x"
    );
    assert!(
        contrast < 1.15,
        "gallery wall leaked 64-voxel summary band across x=576 (c8={m8:.5}, c9={m9:.5}, contrast={contrast:.3}x)"
    );
}

/// Plan 0224 Phase 1 Done-when (a) & (b) on `5 cm` Notre-Dame geometry.
pub(super) fn verify_west_glass_optics_and_gallery_debanding(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &mut Frame,
    gpu: &mut GpuWorld,
    world: &World,
    s: &svet_render::RenderSettings,
) {
    verify_exterior_lancet_dielectric_darkness(device, queue, frame, gpu);
    verify_interior_west_rose_backlit_glow(device, queue, frame, gpu);
    verify_tribune_gallery_seam_debanding(device, queue, frame, gpu, world);

    frame.set_lights(&[]);
    frame.set_lighting(s.lighting);
    frame
        .light_mut()
        .set_light_hooks(svet_render::settings::LightHooks::default());
}

fn verify_metric_probe_reach_and_air_lights(source: &notre_dame::NotreDameSource) {
    for argv in [
        &[][..],
        &["--source", "outdoor"][..],
        &["--source", "ruins"][..],
    ] {
        let ten_cm = flythrough::cli::parse_args_from(argv.iter().copied().map(String::from))
            .expect("10 cm args parse")
            .render_settings();
        assert_eq!(
            (ten_cm.probe_spacing, ten_cm.lighting.lamp_reach),
            (16, 64.0),
            "10 cm scene {argv:?} probe_spacing/lamp_reach drifted"
        );
    }
    let override_nd = flythrough::cli::parse_args_from(
        ["--source", "notre-dame", "--probe-spacing", "20"].map(String::from),
    )
    .expect("override args parse")
    .render_settings();
    assert_eq!(override_nd.probe_spacing, 20);
    assert_eq!(override_nd.lighting.lamp_reach, 480.0);

    for (i, l) in flythrough::notre_dame::interior_lights(0.75)
        .iter()
        .enumerate()
    {
        let v = l.pos.map(|c| c.floor() as i32);
        assert_eq!(
            source.material(v),
            svet_world::AIR,
            "interior_lights[{i}] at {v:?} sits inside solid voxel"
        );
    }
}

/// Wraps [`notre_dame::NotreDameSource`] for a bounded `[cx_lo..cx_hi)` Nave chunk slice by
/// capping the eastern slice cut (`x in [x_cap - 8, x_cap)`) with interior limestone so
/// `--shot nave`'s center-weighted `AutoExposure` meters the enclosed cathedral interior
/// (standing in for the eastern Choir/Apse beyond `cx_hi`) instead of an open slice sky hole.
struct CappedNaveSlice<'a> {
    inner: &'a notre_dame::NotreDameSource,
    x_cap: i32,
}

impl svet_world::WorldSource for CappedNaveSlice<'_> {
    fn chunk(&self, coord: svet_world::ChunkCoord, out: &mut svet_world::layout::Chunk) {
        if coord.0[2] == -1 {
            *out = svet_world::layout::Chunk::uniform(self.inner.rows.marble);
            return;
        }
        self.inner.chunk(coord, out);
        let base = coord.min_voxel().0;
        // Trim invisible exterior flying buttresses (`|y| >= 152`) outside the `|y| = 144`
        // clerestory walls so interior `bake_until` bakes only the cathedral vessel (`< 8 s`).
        if coord.0[1] == -3 {
            for bz in 0..8 {
                for bx in 0..8 {
                    for by in 0..5 {
                        out.set_brick(
                            svet_world::layout::brick_slot([bx, by, bz]),
                            svet_world::layout::Brick::Uniform(svet_world::AIR),
                        );
                    }
                }
            }
        } else if coord.0[1] == 2 {
            for bz in 0..8 {
                for bx in 0..8 {
                    for by in 3..8 {
                        out.set_brick(
                            svet_world::layout::brick_slot([bx, by, bz]),
                            svet_world::layout::Brick::Uniform(svet_world::AIR),
                        );
                    }
                }
            }
        }
        if base[0] + 64 != self.x_cap {
            return;
        }
        if !(-192..192).contains(&base[1]) || !(0..704).contains(&base[2]) {
            return;
        }
        let ashlar = self.inner.rows.ashlar;
        for bz in 0..8 {
            if base[2] + bz * 8 >= 668 {
                continue;
            }
            for by in 0..8 {
                out.set_brick(
                    svet_world::layout::brick_slot([7, by, bz]),
                    svet_world::layout::Brick::Uniform(ashlar),
                );
            }
        }
    }
}

/// Plan 0224 Phase 2 Done-when: `--time 14:00` (`--shot nave`, headlamp off) settled `33 m`
/// sexpartite vault web luminance (`z > 560`) vs lower nave pier luminance (`z in 24..200`).
pub(super) fn verify_daytime_14_00_nave_vault_bounce(s: &svet_render::RenderSettings) {
    let source = notre_dame::NotreDameSource::standalone(1);
    verify_metric_probe_reach_and_air_lights(&source);
    assert!(!s.lighting.lamp, "notre-dame headlamp must default off");

    let nave_ext = ChunkExtent::new([5, -3, -1], [16, 3, 11]);
    let capped = CappedNaveSlice {
        inner: &source,
        x_cap: 16 * 64,
    };
    let table = notre_dame::materials();
    let world = World::generate_with_threads(nave_ext, &capped, &table, 12)
        .with_voxel_size(notre_dame::VOXELS_PER_METER as f32 / 400.0);
    let pool = flythrough::level_pool_units(&world) * svet_render::internals::UNIT_BYTES;
    let Some((device, queue)) = super::software_device(pool) else {
        return;
    };
    let mut gpu = GpuWorld::with_config(
        &device,
        &queue,
        svet_render::GpuWorldConfig {
            budget_bytes: pool.max(64 << 20),
            ..svet_render::GpuWorldConfig::new(svet_render::MirrorWindow::Fixed(nave_ext))
        },
    );
    let nave = source.shot("nave").expect("nave shot exists");
    gpu.set_focus(svet_world::VoxelCoord(nave.eye));
    super::sync_world(&mut gpu, &world, "nave-14-00");

    let internal = s.scale.internal([OUT_W, OUT_H]);
    let mut frame = Frame::with_sizes(&device, &queue, internal, internal);
    frame.apply_settings(s);
    frame.set_far_field(false, [f32::MAX; 6]);
    frame
        .light_mut()
        .set_light_hooks(svet_render::settings::LightHooks {
            sky_rays_off: true,
            ..Default::default()
        });

    let clock = flythrough::daylight::Clock {
        minutes: 14.0 * 60.0,
        ..flythrough::daylight::Clock::default()
    };
    let media = flythrough::hud::Media {
        level_z: (notre_dame::SEINE_WATER_Z + 1) as f32,
        ..flythrough::hud::Media::default()
    };
    let sky_14 = media.on(clock.sky(notre_dame::PARVIS_Z as f32));
    frame.set_sky(Some(sky_14));
    // Bind the 3 Nave daytime bounce fills inside `nave_ext` (`[8..11]`; Crossing/Transept/Choir
    // fills `[11..16]` lie east of `x_cap = 1024`) so software `probe_trace` finishes `< 8 s`.
    frame.set_lights(&flythrough::notre_dame::interior_lights(sky_14.sun.direction[2])[8..11]);
    frame.set_dt(0.8);

    let bake_cfg = BakeSettings {
        brick_samples: 4,
        round: 4,
        ..BakeSettings::default()
    };
    frame
        .light_mut()
        .bake_until(
            &mut gpu,
            &world,
            ChunkExtent::new([14, -3, 7], [16, 3, 11]),
            &bake_cfg,
            &mut |_| {},
        )
        .expect("nave 14:00 clerestory + vault bake");
    let _ = device.poll(wgpu::PollType::wait_indefinitely());

    let center = |v: [i32; 3]| v.map(|c| c as f32 + 0.5);
    let cam = flythrough::camera_looking_at(center(nave.eye), center(nave.target));
    frame.reset_history();
    frame.reset_exposure();
    for _ in 0..2 {
        frame.render_once(&gpu, &cam, &LightSettings::default());
    }
    let _ = device.poll(wgpu::PollType::wait_indefinitely());

    let rgba = svet_render::debug::read_rgba8(&device, &queue, frame.target());
    let pos = svet_render::debug::read_rgba32f(
        &device,
        &queue,
        svet_render::debug::hit_positions(&frame),
    );
    let info =
        svet_render::debug::read_rgba16u(&device, &queue, svet_render::debug::hit_records(&frame));

    let [iw, ih] = frame.internal_size();
    let (mut v_luma, mut v_r, mut v_g, mut v_b, mut v_n) = (0.0f32, 0.0f32, 0.0f32, 0.0f32, 0usize);
    let (mut p_luma, mut p_n) = (0.0f32, 0usize);
    for iy in 0..ih as usize {
        for ix in 0..iw as usize {
            let hi = iy * iw as usize + ix;
            let flags = info[hi][3];
            if (flags & 1) == 0 || (flags & 4) != 0 {
                continue;
            }
            let p = pos[hi];
            let px = &rgba[hi * 4..][..4];
            let luma_norm = srgb_luma(px) / 255.0;
            if p[2] > 560.0 && (896.0..1012.0).contains(&p[0]) && p[1].abs() < 118.0 {
                v_luma += luma_norm;
                v_r += f32::from(px[0]);
                v_g += f32::from(px[1]);
                v_b += f32::from(px[2]);
                v_n += 1;
            } else if (24.0..200.0).contains(&p[2])
                && (430.0..860.0).contains(&p[0])
                && (118.0..152.0).contains(&p[1].abs())
            {
                p_luma += luma_norm;
                p_n += 1;
            }
        }
    }
    assert!(
        v_n >= 8 && p_n >= 40,
        "nave 14:00 ROI missed 33 m vaults ({v_n}) or lower arcade piers ({p_n})"
    );
    let vault_mean_luma = v_luma / v_n as f32;
    let pier_mean_luma = p_luma / p_n as f32;
    let ratio = vault_mean_luma / pier_mean_luma.max(1e-6);
    let (mr, mg, mb) = (v_r / v_n as f32, v_g / v_n as f32, v_b / v_n as f32);
    println!(
        "notre-dame 14:00 nave: vault_mean_luma={vault_mean_luma:.4} ({:.2}/255, rgb=[{mr:.1},{mg:.1},{mb:.1}], n={v_n}), pier_mean_luma={pier_mean_luma:.4} ({:.2}/255, n={p_n}), ratio={ratio:.3}x",
        vault_mean_luma * 255.0,
        pier_mean_luma * 255.0,
    );
    assert!(
        vault_mean_luma > 28.0 / 255.0 && vault_mean_luma >= 0.28 * pier_mean_luma,
        "14:00 nave 33 m sexpartite vaults too dark (vault={vault_mean_luma:.4} [{:.1}/255], pier={pier_mean_luma:.4} [{:.1}/255], ratio={ratio:.3}x)",
        vault_mean_luma * 255.0,
        pier_mean_luma * 255.0,
    );
    assert!(
        mr >= mg && mg >= mb,
        "14:00 nave 33 m vaults lost warm creamy-blonde limestone hue (rgb=[{mr:.1}, {mg:.1}, {mb:.1}])"
    );
}
