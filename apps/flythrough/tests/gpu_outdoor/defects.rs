// `gpu_outdoor`'s Phase 16 readings of the second window's defects (Plan 0086), included by
// `gpu_outdoor.rs` (kept apart for the file-size cap).

mod defects {
    pub(super) mod reading {
        use svet_render::test_support::{FrameSetters, LightSetters};
        use super::super::support;

        /// A frame on `rig` for Phase 16's readings: 320 x 180 native, the store's counters on, the
        /// fly-through's look, voxel leaves, the lamp off, `lighting` over the defaults, `sky`,
        /// the world baked whole when `bake`.
        fn defect_frame(
            rig: &mut support::terms::Rig,
            sky: Option<svet_render::sky::Sky>,
            lighting: impl Fn(svet_render::settings::Lighting) -> svet_render::settings::Lighting,
            hooks: svet_render::settings::LightHooks,
            bake: bool,
        ) -> svet_render::Frame {
            defect_frame_fsr(rig, sky, lighting, hooks, bake, false)
        }

        /// [`defect_frame`], with `fsr2` at 320 x 180 internal under FSR 2 to 480 x 270.
        fn defect_frame_fsr(
            rig: &mut support::terms::Rig,
            sky: Option<svet_render::sky::Sky>,
            lighting: impl Fn(svet_render::settings::Lighting) -> svet_render::settings::Lighting,
            hooks: svet_render::settings::LightHooks,
            bake: bool,
            fsr2: bool,
        ) -> svet_render::Frame {
            let mut f = if fsr2 {
                let mut f = svet_render::Frame::with_sizes(&rig.device, &rig.queue, [320, 180], [480, 270]);
                f.set_upscaler_kind(
                    svet_render::settings::UpscalerKind::Fsr2(svet_render::settings::Fsr2Settings::default()),
                );
                f
            } else {
                svet_render::Frame::new(&rig.device, &rig.queue, 320, 180)
            };
            f.light_mut().set_count_store(true);
            f.light_mut().set_light_hooks(hooks);
            f.set_look(svet_render::settings::LookSettings {
                far_normal: flythrough::LookPreset::DEFAULT.far_normal,
                ..svet_render::settings::LookSettings::default()
            });
            f.set_material_styles(
                &flythrough::outdoor_styles(flythrough::LeafShadow::Voxel),
            );
            f.set_lighting(lighting(svet_render::settings::Lighting {
                lamp: false,
                ..svet_render::settings::Lighting::default()
            }));
            f.set_sky(sky);
            if bake {
                f.light_mut().bake_until(
                    &mut rig.gpu,
                    &rig.world,
                    rig.world.extent(),
                    &svet_render::BakeSettings::default(),
                    &mut |_| {},
                )
                .expect("the store fits");
            }
            f.set_dt(1.0 / 60.0);
            f
        }

        /// Plan 0086 Phase 16 reading 3 (defect 4, the dig flash): the hills of seed 1
        /// (`hills_rig`, the view turned 30 degrees down) at noon on the live queue (the fly-through's settings: coarse 8, near 2,
        /// the default slice), auto exposure (instant, the outdoor range) pinned once the queue
        /// drains, 30 frames, then a 10-voxel box carved where the view meets the ground and 120
        /// frames. Over the display pixels whose lighting hit lies within 64 voxels of the box:
        /// per frame after the dig the excess dots (luminance over 2 times their own at the last
        /// frame and over 2 times the 5 x 5 neighbourhood's mean there), the share changing by over
        /// 16 levels, the sky rays cast and the history's mean age over the region, and the
        /// queue's dig state. Arms: `sky_rays` 0, 1, 1 with `no_clamp`, and the sun off
        /// (`key_off`). `SVET_TEST_ADAPTER` picks the adapter.
        #[test]
        #[ignore = "reading"]
        #[allow(clippy::too_many_lines, reason = "a reading's arms in one place")]
        fn the_dig_flash() {
            use support::defects::{Stepper, dig_ahead, queue_step};
            let noon = flythrough::daylight::Clock::default().sky(flythrough::outdoor::BASE_Z as f32);
            for (arm, rays, no_clamp, key_off) in [
                ("rays 0", 0, false, false),
                ("rays 1", 1, false, false),
                ("rays 1, no clamp", 1, true, false),
                ("rays 1, sun off", 1, false, true),
            ] {
                let Some((mut rig, cam)) = support::terms::hills_rig() else {
                    return;
                };
                // The spawn's view turned 30 degrees down: the dig lands about 35 voxels ahead, as
                // the window's digs did.
                let cam = {
                    let p = cam.position.to_array();
                    let f = cam.basis().0.to_array();
                    let h = (f[0] * f[0] + f[1] * f[1]).sqrt().max(1e-6);
                    let (c, s) = (30f32.to_radians().cos(), 30f32.to_radians().sin());
                    let d = [f[0] / h * c, f[1] / h * c, -s];
                    flythrough::camera_looking_at(p, [p[0] + d[0], p[1] + d[1], p[2] + d[2]])
                };
                let auto = svet_render::exposure::Exposure::Auto(svet_render::exposure::AutoExposure {
                    min: flythrough::cli::OUTDOOR_MIN,
                    ..svet_render::exposure::AutoExposure::instant()
                });
                let mut f = defect_frame(
                    &mut rig,
                    Some(noon),
                    |l| svet_render::settings::Lighting {
                        exposure: auto,
                        ..l
                    },
                    svet_render::settings::LightHooks {
                        no_clamp,
                        key_off,
                        sky_rays_off: rays == 0,
                        ..Default::default()
                    },
                    false,
                );
                f.light_mut().start_bake_queue(
                    &rig.gpu,
                    svet_render::bake::queue_settings(),
                    svet_render::bake::Slice::DEFAULT,
                );
                f.light_mut().set_bake_coarse(8, 2);
                let mut drained = None;
                for i in 0..6000 {
                    queue_step(&mut rig, &mut f, &cam);
                    f.render_once(
                        &rig.gpu,
                        &cam,
                        &svet_render::LightSettings::default(),
                    );
                    if f.light().bake_queue().is_some_and(|q| q.empty()) {
                        drained = Some(i);
                        break;
                    }
                }
                let st =
                    svet_render::debug::read_buffer(&rig.device, &rig.queue, svet_render::debug::exposure_state(&f), 0, 28);
                let ex = svet_render::exposure::ExposureState::from_bytes(&st).current;
                let l = f.lighting();
                f.set_lighting(svet_render::settings::Lighting {
                    exposure: svet_render::exposure::Exposure::Manual(ex),
                    ..l
                });
                let mut s = Stepper::new(&rig, f);
                for _ in 0..30 {
                    queue_step(&mut rig, &mut s.frame, &cam);
                    s.run(&rig, &cam);
                }
                let (min, max) = dig_ahead(&mut rig, &mut s.frame, &cam);
                let mut shots = Vec::new();
                for _ in 0..120 {
                    let q = queue_step(&mut rig, &mut s.frame, &cam);
                    let sh = s.step(&rig, &cam);
                    shots.push((
                        sh,
                        q.digs,
                        s.frame.light().bake_queue().is_some_and(|q| q.digs_settled()),
                    ));
                }
                let lum: Vec<Vec<f32>> = shots
                    .iter()
                    .map(|(sh, _, _)| {
                        sh.display
                            .chunks(4)
                            .map(|p| {
                                0.2126 * f32::from(p[0])
                                    + 0.7152 * f32::from(p[1])
                                    + 0.0722 * f32::from(p[2])
                            })
                            .collect()
                    })
                    .collect();
                let last = shots.last().expect("frames");
                let gl = last.0.hits.len();
                let gw = 160.min(gl);
                let near = |h: &[f32; 4]| {
                    h[3] < 1.0e30
                        && (0..3).all(|k| {
                            let (lo, hi) = (min[k] as f32 - 64.0, max[k] as f32 + 64.0);
                            h[k] >= lo && h[k] <= hi
                        })
                };
                let region: Vec<usize> = (0..320 * 180)
                    .filter(|&i| near(&last.0.hits[support::defects::grid_of(i, 320, 180, gw, gl)]))
                    .collect();
                let gregion: Vec<usize> = (0..gl).filter(|&g| near(&last.0.hits[g])).collect();
                let settled = lum.last().expect("frames");
                let neigh: Vec<f32> = (0..320 * 180)
                    .map(|i| {
                        let (x, y) = (i % 320, i / 320);
                        let (mut s, mut n) = (0.0, 0.0);
                        for dy in -2..=2 {
                            for dx in -2..=2 {
                                let (u, v) = (x + dx, y + dy);
                                if (0..320).contains(&u) && (0..180).contains(&v) {
                                    s += settled[(v * 320 + u) as usize];
                                    n += 1.0;
                                }
                            }
                        }
                        s / n
                    })
                    .collect();
                println!(
                    "reading: {arm}: drained at {drained:?}, exposure {:.3} EV, box {min:?}..{max:?}, region {} px ({} lighting px), on {}",
                    ex.log2(),
                    region.len(),
                    gregion.len(),
                    rig.adapter
                );
                let mut sum = 0usize;
                for k in 0..shots.len() {
                    let excess = region
                        .iter()
                        .filter(|&&i| lum[k][i] > 2.0 * settled[i] && lum[k][i] > 2.0 * neigh[i])
                        .count();
                    if k < 60 {
                        sum += excess;
                    }
                    let moved = if k == 0 {
                        0
                    } else {
                        region
                            .iter()
                            .filter(|&&i| (lum[k][i] - lum[k - 1][i]).abs() > 16.0)
                            .count()
                    };
                    let (sh, digs, settled_q) = &shots[k];
                    let cast = gregion.iter().filter(|&&g| sh.cast[g]).count();
                    let age = gregion.iter().map(|&g| f64::from(sh.age[g])).sum::<f64>()
                        / gregion.len().max(1) as f64;
                    if k < 20 || k % 10 == 9 {
                        println!(
                            "reading: {arm}: frame {}: excess {excess} ({:.2} %), moved {:.2} %, cast {cast}, age {age:.1}, light {:.3} ms, digs {digs}, settled {settled_q}",
                            k + 1,
                            100.0 * excess as f64 / region.len().max(1) as f64,
                            100.0 * moved as f64 / region.len().max(1) as f64,
                            sh.light_ms.unwrap_or(f64::NAN)
                        );
                    }
                }
                println!("reading: {arm}: excess summed over frames 1 to 60: {sum}");
            }
        }

    }
}
