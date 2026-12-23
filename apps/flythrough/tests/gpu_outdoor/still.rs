// `gpu_outdoor`'s stop rule on the occluded rig (Plan 0032 Phase 6's, Plan 0086 Phase 25 bar
// 1), included by `gpu_outdoor.rs` (kept apart for the file-size cap).

mod still {
    use svet_render::test_support::{FrameSetters, LightSetters};
    use super::support;
    use support::terms::Rig;
    use svet_render::{Camera, Frame, LightSettings, exposure::{AutoExposure, Exposure}, settings::{Lighting, UpscalerKind}};

    /// The display's per-pixel changes (levels of 255, the largest channel) over `frames`
    /// still frames at `cam`, after 64 settle frames under an instant auto exposure and then
    /// at its exposure pinned: with `sky` the fly-through's defaults outdoors (noon's sky, the
    /// key light and one sky ray, the lamp off, the store baked whole first, the outdoor
    /// exposure's floor), else the headlamp alone with no sky. FSR 2
    /// from 320 x 180 to 480 x 270 with `fsr2`, else native 320 x 180. The display's width.
    fn changes(rig: &mut Rig, cam: &Camera, sky: bool, fsr2: bool, frames: u32) -> (Vec<Vec<u8>>, usize) {
        let c = changes_with(rig, cam, sky, fsr2, frames, Arm::default());
        (c.px, c.width)
    }

    /// A term split's arm: the sky rays (`None`: the defaults' count), the key light off, the
    /// missing-light chain off (`MissingLight::Black`).
    #[derive(Clone, Copy, Default)]
    struct Arm {
        sky_rays: Option<u32>,
        key_off: bool,
        chain_off: bool,
    }

    /// [`changes_with`]'s read: the per-pixel changes and the display's width.
    struct Changes {
        px: Vec<Vec<u8>>,
        width: usize,
    }

    /// [`changes`] under `arm`, the store counted.
    fn changes_with(rig: &mut Rig, cam: &Camera, sky: bool, fsr2: bool, frames: u32, arm: Arm) -> Changes {
        let mut f = if fsr2 {
            let mut f = Frame::with_sizes(&rig.device, &rig.queue, [320, 180], [480, 270]);
            f.set_upscaler_kind(
                UpscalerKind::Fsr2(svet_render::settings::Fsr2Settings::default()),
            );
            f
        } else {
            Frame::new(&rig.device, &rig.queue, 320, 180)
        };
        f.set_look(svet_render::settings::LookSettings {
            far_normal: flythrough::LookPreset::DEFAULT.far_normal,
            ..svet_render::settings::LookSettings::default()
        });
        let base = Lighting {
            lamp: !sky,
            lamp_bounce: false,
            ..Lighting::default()
        };
        if arm.sky_rays == Some(0) {
            f.light_mut()
                .set_light_hooks(svet_render::settings::LightHooks {
                    sky_rays_off: true,
                    ..Default::default()
                });
        }
        f.light_mut().set_count_store(true);
        f.light_mut().set_light_hooks(svet_render::settings::LightHooks {
            key_off: arm.key_off,
            ..Default::default()
        });
        let auto = if sky {
            AutoExposure {
                min: flythrough::cli::OUTDOOR_MIN,
                ..AutoExposure::instant()
            }
        } else {
            AutoExposure::instant()
        };
        f.set_lighting(Lighting {
            exposure: Exposure::Auto(auto),
            ..base
        });
        if sky {
            f.set_material_styles(
                &flythrough::outdoor_styles(flythrough::LeafShadow::default()),
            );
            let noon =
                flythrough::daylight::Clock::default().sky(flythrough::outdoor::BASE_Z as f32);
            f.set_sky(Some(noon));
            f.light_mut().bake_until(
                &mut rig.gpu,
                &rig.world,
                rig.world.extent(),
                &svet_render::BakeSettings::default(),
                &mut |_| {},
            )
            .expect("the store fits");
            if arm.chain_off {
                f.light_mut().set_missing_light(svet_render::settings::MissingLight::Black);
            }
        }
        f.set_dt(1.0 / 60.0);
        let light = LightSettings::default();
        for _ in 0..64 {
            f.render_once(&rig.gpu, cam, &light);
        }
        let st = svet_render::debug::read_buffer(&rig.device, &rig.queue, svet_render::debug::exposure_state(&f), 0, 28);
        let e = svet_render::exposure::ExposureState::from_bytes(&st).current;
        f.set_lighting(Lighting {
            exposure: Exposure::Manual(e),
            ..base
        });
        let read = |f: &Frame| svet_render::debug::read_rgba8(&rig.device, &rig.queue, f.target());
        let mut last = read(&f);
        let mut per_px: Vec<Vec<u8>> = vec![Vec::new(); last.len() / 4];
        for _ in 0..frames {
            f.render_once(&rig.gpu, cam, &light);
            let now = read(&f);
            for (i, (a, b)) in now.chunks(4).zip(last.chunks(4)).enumerate() {
                per_px[i].push((0..3).map(|k| a[k].abs_diff(b[k])).max().unwrap_or(0));
            }
            last = now;
        }
        Changes {
            px: per_px,
            width: f.target().width() as usize,
        }
    }

    /// The 99th percentile of the changes of the display pixels in `region`, and their count.
    fn p99(px: &[Vec<u8>], width: usize, region: &dyn Fn(usize, usize) -> bool) -> (u8, usize) {
        let inside: Vec<usize> = (0..px.len())
            .filter(|&i| region(i % width, i / width))
            .collect();
        let mut v: Vec<u8> = inside.iter().flat_map(|&i| px[i].iter().copied()).collect();
        v.sort_unstable();
        (v.get(v.len() * 99 / 100).copied().unwrap_or(0), inside.len())
    }

    /// Plan 0032 Phase 6's stop rule on the tunnel (`--source outdoor --spawn inside`, seed 1,
    /// noon, facing out), read: over `frames` still frames, the 99th-percentile frame-to-frame
    /// change of the display over the mouth's rim band (the sky ray's hit rate 0.3 to 0.6) and
    /// over the far end (under 0.05) at the defaults, beside the headlamp's at the same pose
    /// with the sky off. Printed; Plan 0086 Phase 25 bar 1's claim is the first at or under the
    /// second in both regions. Per region (rim band, far end) the two p99s (sky, headlamp);
    /// `None` without a device.
    pub(super) fn tunnel_beside_the_lamp(frames: u32, fsr2: bool) -> Option<[(u8, u8); 2]> {
        let (mut rig, views) = support::terms::tunnel_rig()?;
        let (_, cam) = &views[0];
        let (rate, gw) = support::terms::hit_rates(&rig, cam);
        let gh = rate.len() / gw;
        let (sky_px, w) = changes(&mut rig, cam, true, fsr2, frames);
        let (lamp_px, _) = changes(&mut rig, cam, false, fsr2, frames);
        let h = sky_px.len() / w;
        let at = |x: usize, y: usize| rate[(y * gh / h) * gw + x * gw / w];
        let rim = |x: usize, y: usize| at(x, y).is_some_and(|r| (0.3..0.6).contains(&r));
        let far = |x: usize, y: usize| at(x, y).is_some_and(|r| r < 0.05);
        let mut out = [(0, 0); 2];
        for (k, (name, region)) in [
            ("rim band", &rim as &dyn Fn(usize, usize) -> bool),
            ("far end", &far),
        ]
        .into_iter()
        .enumerate()
        {
            let (s, n) = p99(&sky_px, w, region);
            let (l, _) = p99(&lamp_px, w, region);
            println!(
                "tunnel on {}, {name}: {n} display pixels, p99 change sky {s}, headlamp {l} ({frames} frames, fsr2 {fsr2})",
                rig.adapter
            );
            out[k] = (s, l);
        }
        Some(out)
    }

    /// Plan 0086 Phase 25 bar 1, written by Plan 0094 Phase 8: the tunnel (`--source outdoor
    /// --spawn inside`, seed 1, noon, facing out) at the defaults, 128 still frames under FSR 2
    /// from 320 x 180 to 480 x 270: the p99 frame-to-frame display change over the mouth's rim
    /// band (the sky ray's hit rate 0.3 to 0.6) is at or under the headlamp's over the same
    /// region at the same pose with the sky off, under the same upscaler. The far end's (under
    /// 0.05) is printed beside the headlamp's, not asserted: its remainder is attributed by term
    /// in `reading::the_tunnel_far_end_by_term`. `SVET_TEST_ADAPTER` picks the adapter (unset:
    /// lavapipe).
    #[test]
    #[ignore = "soak"]
    fn the_tunnel_is_as_still_as_the_lamp_lit_floor() {
        let Some([(rim_sky, rim_lamp), (far_sky, far_lamp)]) = tunnel_beside_the_lamp(128, true) else {
            return;
        };
        println!("far end, printed and not asserted: sky {far_sky}, the headlamp's {far_lamp}");
        assert!(rim_sky <= rim_lamp, "rim band: sky {rim_sky} against the headlamp's {rim_lamp}");
    }

}
