//! The beacon vein's readings (Plan 0126 Phase 2, an exploration phase): how far a beacon
//! lights through the baked store, its bloom, the eye's exposure past it, its stillness, and a
//! beacon list light beside the baked term. Readings only: every test is `#[ignore]`d inside
//! `mod reading`, prints lines and asserts nothing about the image. Run one with
//! `SVET_TEST_ADAPTER=rtx cargo nextest run -p flythrough --test gpu_beacon --run-ignored only
//! -E 'test(=reading::<name>)' --no-capture` (unset, lavapipe).

mod support;

mod reading {
    use super::support::*;
    use flythrough::cave::{CaveSource, LEVEL_CHUNKS, ORE_KIND_ROWS, OreKinds};
    use flythrough::{BEACON_FAR_POSE, BEACON_POSE, Pose, VEIN_POSE};
    use svet_render::exposure::Exposure;
    use svet_render::test_support::FrameSetters;
    use svet_render::{
        Camera, Frame, GpuWorld, GpuWorldConfig, Light, LightSettings, MirrorWindow, Profile,
        RenderSettings, debug, wgpu,
    };
    use svet_world::{AIR, ChunkExtent, Material, MaterialTable, World};

    /// The dim and beacon rows' emission over the ore's (Phase 1's provisional rows).
    const DIM: f32 = 0.35;
    const BEACON: f32 = 5.0;

    /// The beacon light by the peak `[46, 47, 17]` (`BEACON_POSE`'s line's start).
    const LIGHT: [f32; 3] = [733.5, 751.5, 272.5];

    /// The chunks every reading bakes: the line from the light to `BEACON_FAR_POSE` and a chunk
    /// around it, down to the floor under it, and `VEIN_POSE`'s chunk and its
    /// neighbours.
    const LINE_CHUNKS: ([i32; 3], [i32; 3]) = ([10, 6, 2], [14, 13, 7]);
    const VEIN_CHUNKS: ([i32; 3], [i32; 3]) = ([10, 9, 2], [13, 12, 5]);

    /// The readings' output size.
    const SIZE: [u32; 2] = [640, 360];

    /// The level (seed 1) under one kind, or three with the dim and beacon rows at [`DIM`] and
    /// [`BEACON`] times the ore's emission, mirrored whole.
    struct Level {
        device: wgpu::Device,
        queue: wgpu::Queue,
        gpu: GpuWorld,
        world: World,
        adapter: String,
        kinds: OreKinds,
    }

    fn table(three: bool) -> MaterialTable {
        let base = flythrough::with_emissive_ore(&flythrough::cave_materials());
        if !three {
            return base;
        }
        let rows = flythrough::with_ore_kind_rows(&base);
        let ore = flythrough::ORE_EMISSION;
        let mut t = MaterialTable::new();
        for row in rows.rows().iter().skip(1) {
            let mut m: Material = row.clone();
            if m.name == ORE_KIND_ROWS[0] {
                m.emission = ore.map(|c| c * DIM);
            } else if m.name == ORE_KIND_ROWS[1] {
                m.emission = ore.map(|c| c * BEACON);
            }
            t.push(m);
        }
        t
    }

    fn level(three: bool) -> Option<Level> {
        let table = table(three);
        let kinds = if three {
            OreKinds::three(&table).expect("the rows are there")
        } else {
            OreKinds::ONE
        };
        let source =
            CaveSource::new(1, ChunkExtent::new([0, 0, 0], LEVEL_CHUNKS)).with_ore_kinds(kinds);
        let world = World::generate(source.extent, &source, &table);
        let pool = flythrough::level_pool_units(&world, false) * svet_render::internals::UNIT_BYTES;
        let (device, queue, adapter) = reading_device(pool)?;
        let cfg = GpuWorldConfig {
            budget_bytes: 256 << 20,
            ..GpuWorldConfig::new(MirrorWindow::Fixed(world.extent()))
        };
        let mut gpu = GpuWorld::with_config(&device, &queue, cfg);
        gpu.set_focus(source.spawn());
        for _ in 0..4 {
            gpu.sync_now(&world, &device, &queue)
                .expect("mirror fits the adapter");
        }
        Some(Level {
            device,
            queue,
            gpu,
            world,
            adapter,
            kinds,
        })
    }

    /// The floor profile's settings with the bloom at `bloom` levels, the lamp `lamp`, and the
    /// fly-through cave's auto exposure (ceiling and highlight pull as `gpu_bloom_golden`'s vein
    /// still), or a manual exposure of 1.
    fn settings(bloom: Option<u32>, lamp: bool, auto: bool) -> RenderSettings {
        let mut s = RenderSettings::profile(Profile::Floor);
        if let Some(b) = bloom {
            s.bloom_levels = b;
        }
        s.lighting.lamp = lamp;
        if auto {
            if let Exposure::Auto(a) = &mut s.lighting.exposure {
                a.max = 4.0;
                a.highlight_max_pull_ev = Some(1.5);
            }
        } else {
            s.lighting.exposure = Exposure::Manual(1.0);
        }
        s
    }

    /// A frame at [`SIZE`] on `l` under `s`, its store baked over the chunks `chunks` (with the
    /// bake's clamp when `clamp`), 64 samples a brick direction.
    fn baked_frame(
        l: &mut Level,
        s: &RenderSettings,
        chunks: &[([i32; 3], [i32; 3])],
        clamp: bool,
    ) -> Frame {
        let internal = s.scale.internal(SIZE);
        let mut frame = Frame::with_sizes(&l.device, &l.queue, internal, SIZE);
        frame.set_upscaler_kind(svet_render::settings::UpscalerKind::Fsr2(
            svet_render::settings::Fsr2Settings {
                sharpness: 0.5,
                ..svet_render::settings::Fsr2Settings::default()
            },
        ));
        frame.apply_settings(s);
        frame.set_dt(1.0 / 60.0);
        let bake = svet_render::BakeSettings {
            round: 64,
            brick_samples: 64,
            clamp,
            ..svet_render::BakeSettings::default()
        };
        for &(lo, hi) in chunks {
            frame
                .light_mut()
                .bake_until(
                    &mut l.gpu,
                    &l.world,
                    ChunkExtent::new(lo, hi),
                    &bake,
                    &mut |_| {},
                )
                .expect("the extent fits the pool");
        }
        frame
    }

    fn lum(c: [f32; 4]) -> f64 {
        0.2126 * f64::from(c[0]) + 0.7152 * f64::from(c[1]) + 0.0722 * f64::from(c[2])
    }

    fn luma8(p: &[u8]) -> f64 {
        0.2126 * f64::from(p[0]) + 0.7152 * f64::from(p[1]) + 0.0722 * f64::from(p[2])
    }

    /// The eye's exposure in EV.
    fn eye_ev(l: &Level, frame: &Frame) -> f64 {
        let e = svet_render::exposure::ExposureState::from_bytes(&debug::read_buffer(
            &l.device,
            &l.queue,
            debug::exposure_state(frame),
            0,
            32,
        ));
        f64::from(e.current).log2()
    }

    /// The line's unit direction out of the light (toward `BEACON_POSE`).
    fn line_dir() -> [f32; 3] {
        let d = [0, 1, 2].map(|k| BEACON_POSE.position[k] - LIGHT[k]);
        let n = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
        d.map(|c| c / n)
    }

    /// The floor under the line `m` metres out from the light: the top of the first solid voxel
    /// below, and a camera over it looking straight down from 2 m up (less under a low roof).
    fn floor_at(world: &World, m: f32) -> ([f32; 3], Camera) {
        let d = line_dir();
        let p = [0, 1, 2].map(|k| LIGHT[k] + d[k] * m * 10.0);
        let (x, y) = (p[0].floor() as i32, p[1].floor() as i32);
        let mut z = p[2].floor() as i32;
        while world.material_at([x, y, z]) == Some(AIR) {
            z -= 1;
        }
        let top = z as f32 + 1.0;
        let h = (p[2] - top - 1.0).clamp(2.0, 20.0);
        let cam = Camera {
            position: [p[0], p[1], top + h].into(),
            yaw: 0.0,
            pitch: (-89.5f32).to_radians(),
            vfov: 70f32.to_radians(),
        };
        ([p[0], p[1], top], cam)
    }

    /// The mean luminance of the lighting pixels of `tex` whose hit lies on the floor point
    /// `at` (within a voxel across, on its top face).
    fn floor_mean(l: &Level, frame: &Frame, tex: &wgpu::Texture, at: [f32; 3]) -> (f64, usize) {
        let pos = debug::read_rgba32f(&l.device, &l.queue, debug::light_hit_positions(frame));
        let val = debug::read_rgba16f(&l.device, &l.queue, tex);
        let (mut s, mut n) = (0.0, 0usize);
        for (p, v) in pos.iter().zip(&val) {
            let near = (p[0] - at[0]).abs() < 1.0 && (p[1] - at[1]).abs() < 1.0;
            if near && (p[2] - at[2]).abs() < 0.05 {
                s += lum(*v);
                n += 1;
            }
        }
        (s / n.max(1) as f64, n)
    }

    /// The baked emissive term and the list's direct term on the floor `m` metres out, after
    /// 8 frames.
    fn floor_terms(l: &Level, frame: &mut Frame, m: f32) -> (f64, f64, usize) {
        let (at, cam) = floor_at(&l.world, m);
        for _ in 0..8 {
            frame.render_once(&l.gpu, &cam, &LightSettings::default());
        }
        let (b, n) = floor_mean(l, frame, debug::accumulated(frame), at);
        let (d, _) = floor_mean(l, frame, debug::direct(frame), at);
        (b, d, n)
    }

    /// The probe light's intensity the calibration starts from (reach 141 voxels at the
    /// default floor of 0.1).
    const PROBE: f64 = 2000.0;

    /// At `BEACON_POSE`, lamp off, manual exposure 1: on the lighting pixels whose hit lies 0.5
    /// to 1.5 m (and 1.5 to 2.5, 4.5 to 5.5) from the light, the beacon row's own baked term
    /// (scale 1 less scale 0) over `probe`'s direct term, median; prints the three bands and
    /// returns the intensity that matches the first: `probe`'s times its median.
    fn wall_calibration(l: &Level, f: &mut Frame, beacon: u16, probe: Light) -> f64 {
        let cam = BEACON_POSE.camera();
        let mut shot = |scale: f32, lights: &[Light]| {
            f.set_emission_scales(beacon, scale, scale);
            f.set_lights(lights);
            for _ in 0..8 {
                f.render_once(&l.gpu, &cam, &LightSettings::default());
            }
            (
                debug::read_rgba32f(&l.device, &l.queue, debug::light_hit_positions(f)),
                debug::read_rgba16f(&l.device, &l.queue, debug::accumulated(f)),
                debug::read_rgba16f(&l.device, &l.queue, debug::direct(f)),
            )
        };
        let (pos, b0, _) = shot(0.0, &[]);
        let (_, b5, _) = shot(1.0, &[]);
        let (_, _, d) = shot(0.0, &[probe]);
        let mut first = 0.0;
        for (lo, hi) in [(5.0f32, 15.0f32), (15.0, 25.0), (45.0, 55.0)] {
            let mut r: Vec<f64> = (0..pos.len())
                .filter(|&i| {
                    let p = pos[i];
                    let e = ((p[0] - LIGHT[0]).powi(2)
                        + (p[1] - LIGHT[1]).powi(2)
                        + (p[2] - LIGHT[2]).powi(2))
                    .sqrt();
                    (lo..hi).contains(&e) && lum(d[i]) > 0.0
                })
                .map(|i| (lum(b5[i]) - lum(b0[i])) / lum(d[i]))
                .collect();
            r.sort_by(f64::total_cmp);
            let med = r.get(r.len() / 2).copied().unwrap_or(f64::NAN);
            println!(
                "calibration band {:.1} to {:.1} m: {} lit pixels, own baked over probe direct median {med:.4}",
                lo / 10.0,
                hi / 10.0,
                r.len()
            );
            if lo == 5.0 {
                first = med;
            }
        }
        f64::from(probe.intensity) * first
    }

    /// The distances out of the light the line readings take, in metres: 1, then every 2 m.
    fn line_metres() -> Vec<f32> {
        std::iter::once(1.0)
            .chain((1..=16).map(|i| i as f32 * 2.0))
            .collect()
    }

    /// Readings 1 and 7: the floor's baked term every 2 m along the line from the light to
    /// `BEACON_FAR_POSE`, under one kind, and under three with the beacon row at 0, 5 and 8
    /// times the ore (the frame's emission scale over a 5-times row), lamp off, manual
    /// exposure 1; the beacon's own term (5 or 8 times less 0) and its share of the one-kind
    /// floor; then a beacon list light at `LIGHT` of intensity 100 beside them; and the bake's
    /// clamp on and off at the beacon's chunk.
    #[test]
    #[ignore = "reading"]
    fn baked_reach() {
        let Some(mut one) = level(false) else {
            return;
        };
        let s = settings(None, false, false);
        let mut f1 = baked_frame(&mut one, &s, &[LINE_CHUNKS], false);
        let base: Vec<_> = line_metres()
            .into_iter()
            .map(|m| floor_terms(&one, &mut f1, m))
            .collect();
        drop(f1);
        drop(one);
        let mut three = level(true).expect("the adapter opened once");
        println!("adapter {}, kinds {:?}", three.adapter, three.kinds.ids);
        let beacon = three.kinds.ids[2];
        let mut f3 = baked_frame(&mut three, &s, &[LINE_CHUNKS], false);
        let at = |scale: f32, lights: &[Light], f: &mut Frame| -> Vec<(f64, f64, usize)> {
            f.set_emission_scales(beacon, scale, scale);
            f.set_lights(lights);
            line_metres()
                .into_iter()
                .map(|m| floor_terms(&three, f, m))
                .collect()
        };
        let zero = at(0.0, &[], &mut f3);
        let five = at(1.0, &[], &mut f3);
        let eight = at(1.6, &[], &mut f3);
        let beacon_light = |i: f64| Light {
            color: flythrough::beacons::color(),
            ..Light::point(LIGHT, i as f32)
        };
        let lit = at(0.0, &[beacon_light(PROBE)], &mut f3);

        // The intensity whose term 1 m from the light equals the beacon's own baked term there
        // (5 times), on the walls `BEACON_POSE` sees, from the probe's; and the line again with
        // a light of it.
        let cal = wall_calibration(&three, &mut f3, beacon, beacon_light(PROBE));
        let with = at(1.0, &[beacon_light(cal)], &mut f3);
        let consts = at(
            1.0,
            &[beacon_light(f64::from(flythrough::beacons::INTENSITY))],
            &mut f3,
        );
        println!(
            "m | floor px | one | three b0 | three b5 | three b8 | own 5x | own 8x | add 5x / one | \
             add 8x / one | direct probe | direct cal | (b5 + cal) / b5 | direct const | (b5 + const) / b5"
        );
        println!(
            "probe intensity {PROBE}; calibrated intensity {cal:.1}; constant {}",
            flythrough::beacons::INTENSITY
        );
        for (i, m) in line_metres().into_iter().enumerate() {
            let own5 = five[i].0 - zero[i].0;
            let own8 = eight[i].0 - zero[i].0;
            println!(
                "{m:>4.0} | {:>3} | {:.4} | {:.4} | {:.4} | {:.4} | {:.4} | {:.4} | {:+.3} | {:+.3} | {:.4} | \
                 {:.4} | {:.3} | {:.4} | {:.3}",
                five[i].2,
                base[i].0,
                zero[i].0,
                five[i].0,
                eight[i].0,
                own5,
                own8,
                (five[i].0 - base[i].0) / base[i].0,
                (eight[i].0 - base[i].0) / base[i].0,
                lit[i].1,
                with[i].1,
                (five[i].0 + with[i].1) / five[i].0,
                consts[i].1,
                (five[i].0 + consts[i].1) / five[i].0,
            );
        }
        drop(f3);
        // The clamp: the beacon's chunk and its neighbours baked again with the clamp on.
        let c = LIGHT.map(|v| (v as i32).div_euclid(64));
        let near = (
            [c[0] - 1, c[1] - 1, c[2] - 2],
            [c[0] + 2, c[1] + 2, c[2] + 2],
        );
        for clamp in [false, true] {
            let mut f = baked_frame(&mut three, &s, &[near], clamp);
            let v: Vec<String> = [1.0f32, 2.0, 4.0]
                .into_iter()
                .map(|m| format!("{m} m {:.4}", floor_terms(&three, &mut f, m).0))
                .collect();
            println!(
                "bake clamp {clamp}, beacon 5x, chunks {near:?}: {}",
                v.join(", ")
            );
        }
    }

    /// The still at `pose` under `s` after `frames` frames: the display bytes, the beacon's own
    /// output pixels (hit records on the beacon row), and the eye's EV.
    fn still(
        l: &Level,
        f: &mut Frame,
        pose: &Pose,
        s: &RenderSettings,
        frames: u32,
    ) -> (Vec<u8>, Vec<bool>, f64) {
        f.apply_settings(s);
        f.reset_exposure();
        let cam = pose.camera();
        for _ in 0..frames {
            f.render_once(&l.gpu, &cam, &LightSettings::default());
        }
        let internal = f.internal_size();
        let rec = debug::read_rgba16u(&l.device, &l.queue, debug::hit_records(f));
        let beacon = l.kinds.ids[2];
        let mask = (0..SIZE[0] * SIZE[1])
            .map(|i| {
                let (x, y) = (i % SIZE[0], i / SIZE[0]);
                let (u, v) = (x * internal[0] / SIZE[0], y * internal[1] / SIZE[1]);
                let r = rec[(v * internal[0] + u) as usize];
                r[3] & 1 != 0 && r[2] == beacon
            })
            .collect();
        (
            debug::read_rgba8(&l.device, &l.queue, f.target()),
            mask,
            eye_ev(l, f),
        )
    }

    /// Each output pixel's distance in pixels to the nearest pixel of `mask`, up to `cap`.
    fn distance_to(mask: &[bool], cap: i64) -> Vec<f64> {
        let w = SIZE[0] as i64;
        let h = SIZE[1] as i64;
        let mut d = vec![f64::INFINITY; mask.len()];
        for (i, _) in mask.iter().enumerate().filter(|(_, m)| **m) {
            let (a, b) = (i as i64 % w, i as i64 / w);
            for y in (b - cap).max(0)..(b + cap + 1).min(h) {
                for x in (a - cap).max(0)..(a + cap + 1).min(w) {
                    let k = (y * w + x) as usize;
                    let e = (((x - a).pow(2) + (y - b).pow(2)) as f64).sqrt();
                    if e < d[k] {
                        d[k] = e;
                    }
                }
            }
        }
        d
    }

    /// Reading 2: at `BEACON_POSE` and `BEACON_FAR_POSE`, lamp off and on, the beacon row at 5
    /// and 8 times: the bloom's halo radius in output pixels at 640 x 360, the first one-pixel
    /// ring out from the beacon's own pixels whose mean addition (the still with the floor
    /// profile's bloom less the same still with the bloom off, luma in /255) falls under 2/255.
    #[test]
    #[ignore = "reading"]
    fn bloom_halo() {
        let Some(mut l) = level(true) else {
            return;
        };
        println!("adapter {}", l.adapter);
        let beacon = l.kinds.ids[2];
        let mut f = baked_frame(&mut l, &settings(None, false, true), &[LINE_CHUNKS], false);
        for pose in [BEACON_POSE, BEACON_FAR_POSE] {
            for lamp in [false, true] {
                for (ratio, scale) in [(5, 1.0), (8, 1.6)] {
                    f.set_emission_scales(beacon, scale, scale);
                    let (on, mask, ev_on) =
                        still(&l, &mut f, &pose, &settings(None, lamp, true), 64);
                    let (off, _, ev_off) =
                        still(&l, &mut f, &pose, &settings(Some(0), lamp, true), 64);
                    let px = mask.iter().filter(|m| **m).count();
                    let d = distance_to(&mask, 120);
                    let mut radius = None;
                    let mut rings = Vec::new();
                    for r in 1..=120 {
                        let (lo, hi) = (r as f64 - 0.5, r as f64 + 0.5);
                        let add: Vec<f64> = d
                            .iter()
                            .enumerate()
                            .filter(|(_, e)| (lo..hi).contains(*e))
                            .map(|(i, _)| luma8(&on[4 * i..]) - luma8(&off[4 * i..]))
                            .collect();
                        let mean = add.iter().sum::<f64>() / add.len().max(1) as f64;
                        if [1, 2, 4, 8, 16, 32].contains(&r) {
                            rings.push(format!("{r}px {mean:.2}"));
                        }
                        if radius.is_none() && mean < 2.0 {
                            radius = Some(r);
                        }
                    }
                    println!(
                        "{} lamp {lamp} beacon {ratio}x: {px} beacon px, eye {ev_on:+.2} EV (bloom off {ev_off:+.2}); \
                         halo radius {radius:?} px; ring add /255: {}",
                        pose.name,
                        rings.join(", ")
                    );
                }
            }
        }
    }

    /// Reading 3: the eye's exposure over a flight from `BEACON_FAR_POSE` to `BEACON_POSE`'s
    /// point at 20 voxels a second (600 frames, after 240 still at the start), then a turn of
    /// 180 degrees there over 120 frames and 120 more still; lamp off and on, under one kind and
    /// with the beacon row at 5, 8 and 12 times (12 with the dim row at 0.25): the highest and
    /// lowest EV over the flight and the turn.
    #[test]
    #[ignore = "reading"]
    fn eye_swing() {
        for three in [false, true] {
            let Some(mut l) = level(three) else {
                return;
            };
            println!("adapter {}", l.adapter);
            let mut f = baked_frame(&mut l, &settings(None, false, true), &[LINE_CHUNKS], false);
            // (beacon over ore, the beacon row's scale, the dim row's scale): 5, 8 and the
            // window's pick, 12 times with the dim at 0.25 of the ore.
            let scales: &[(u32, f32, f32)] = if three {
                &[(5, 1.0, 1.0), (8, 1.6, 1.0), (12, 2.4, 0.25 / DIM)]
            } else {
                &[(1, 1.0, 1.0)]
            };
            for &(ratio, scale, dim) in scales {
                if three {
                    f.set_emission_scales(l.kinds.ids[2], scale, scale);
                    f.set_emission_scales(l.kinds.ids[0], dim, dim);
                }
                for lamp in [false, true] {
                    f.apply_settings(&settings(None, lamp, true));
                    f.reset_exposure();
                    let a = BEACON_FAR_POSE;
                    let b = BEACON_POSE;
                    let mut cam = a.camera();
                    for _ in 0..240 {
                        f.render_once(&l.gpu, &cam, &LightSettings::default());
                    }
                    let start = eye_ev(&l, &f);
                    let mut evs = Vec::new();
                    for i in 1..=600 {
                        let t = i as f32 / 600.0;
                        cam.position = [0, 1, 2]
                            .map(|k| a.position[k] + (b.position[k] - a.position[k]) * t)
                            .into();
                        f.render_once(&l.gpu, &cam, &LightSettings::default());
                        evs.push(eye_ev(&l, &f));
                    }
                    let at_near = eye_ev(&l, &f);
                    let yaw0 = a.yaw_deg;
                    for i in 1..=240 {
                        let t = (i as f32 / 120.0).min(1.0);
                        cam.yaw = (yaw0 + 180.0 * t).to_radians();
                        f.render_once(&l.gpu, &cam, &LightSettings::default());
                        evs.push(eye_ev(&l, &f));
                    }
                    let hi = evs.iter().copied().fold(f64::MIN, f64::max);
                    let lo = evs.iter().copied().fold(f64::MAX, f64::min);
                    println!(
                        "{} lamp {lamp}: start {start:+.2} EV, at the near point {at_near:+.2}, \
                         end {:+.2}; highest {hi:+.2}, lowest {lo:+.2}, swing {:.2} EV",
                        if three {
                            format!("three, beacon {ratio}x")
                        } else {
                            "one".into()
                        },
                        evs.last().copied().unwrap_or(0.0),
                        hi - lo
                    );
                }
            }
        }
    }

    /// The still statistics over `frames` frames at `pose` after `settle` frames, lamp off:
    /// the display luma's mean |d| between consecutive frames over every pixel (/255), the
    /// largest such frame mean, and the per-pixel standard deviation over the frames on the
    /// pixels whose hit is no ore row (mean and 90th percentile, /255).
    fn still_stats(l: &Level, f: &mut Frame, pose: &Pose, settle: u32, frames: usize) -> String {
        f.apply_settings(&settings(None, false, true));
        f.reset_exposure();
        let cam = pose.camera();
        for _ in 0..settle {
            f.render_once(&l.gpu, &cam, &LightSettings::default());
        }
        let n = (SIZE[0] * SIZE[1]) as usize;
        let (mut sum, mut sum2) = (vec![0.0f64; n], vec![0.0f64; n]);
        let mut prev: Option<Vec<f64>> = None;
        let mut steps = Vec::new();
        for _ in 0..frames {
            f.render_once(&l.gpu, &cam, &LightSettings::default());
            let img = debug::read_rgba8(&l.device, &l.queue, f.target());
            let y: Vec<f64> = img.chunks(4).map(luma8).collect();
            for i in 0..n {
                sum[i] += y[i];
                sum2[i] += y[i] * y[i];
            }
            if let Some(p) = &prev {
                steps.push(y.iter().zip(p).map(|(a, b)| (a - b).abs()).sum::<f64>() / n as f64);
            }
            prev = Some(y);
        }
        let internal = f.internal_size();
        let rec = debug::read_rgba16u(&l.device, &l.queue, debug::hit_records(f));
        let ores = l.kinds.ids;
        let mut sd: Vec<f64> = (0..n)
            .filter(|&i| {
                let (x, y) = (i as u32 % SIZE[0], i as u32 / SIZE[0]);
                let (u, v) = (x * internal[0] / SIZE[0], y * internal[1] / SIZE[1]);
                let r = rec[(v * internal[0] + u) as usize];
                r[3] & 1 != 0 && !ores.contains(&r[2])
            })
            .map(|i| {
                let m = sum[i] / frames as f64;
                (sum2[i] / frames as f64 - m * m).max(0.0).sqrt()
            })
            .collect();
        sd.sort_by(f64::total_cmp);
        let mean = sd.iter().sum::<f64>() / sd.len().max(1) as f64;
        let p90 = sd.get(sd.len() * 9 / 10).copied().unwrap_or(0.0);
        let flick = steps.iter().sum::<f64>() / steps.len().max(1) as f64;
        let worst = steps.iter().copied().fold(0.0, f64::max);
        format!(
            "{}: eye {:+.2} EV; flicker mean {flick:.4} /255 a frame, worst {worst:.4}; wall \
             pixels {} grain sd mean {mean:.3} p90 {p90:.3} /255",
            pose.name,
            eye_ev(l, f),
            sd.len()
        )
    }

    /// Reading 4: at `BEACON_POSE` with the beacon row at 8 times, and at `VEIN_POSE` under one
    /// kind (its ordinary vein), lamp off, 240 frames to settle then 120 read (see
    /// [`still_stats`]).
    #[test]
    #[ignore = "reading"]
    fn still_grain() {
        let Some(mut l) = level(true) else {
            return;
        };
        println!("adapter {}", l.adapter);
        let mut f = baked_frame(&mut l, &settings(None, false, true), &[LINE_CHUNKS], false);
        f.set_emission_scales(l.kinds.ids[2], 1.6, 1.6);
        println!(
            "three, beacon 8x, {}",
            still_stats(&l, &mut f, &BEACON_POSE, 240, 120)
        );
        f.set_emission_scales(l.kinds.ids[2], 1.0, 1.0);
        println!(
            "three, beacon 5x, {}",
            still_stats(&l, &mut f, &BEACON_POSE, 240, 120)
        );
        drop(f);
        drop(l);
        let mut one = level(false).expect("the adapter opened once");
        let mut f = baked_frame(
            &mut one,
            &settings(None, false, true),
            &[VEIN_CHUNKS],
            false,
        );
        println!("one, {}", still_stats(&one, &mut f, &VEIN_POSE, 240, 120));
    }

    /// Reading 5: the goldens' cave (seed 7, `[0, 6)^3`) under one kind and three: the chunks
    /// whose exposed emitters pass the mirror's per-chunk cap, and for each chunk holding dim
    /// emitters with a beacon chunk within the light radius, the share of the candidate weight
    /// (ADR-0025's power) within the radius its own chunk takes, under both.
    #[test]
    #[ignore = "reading"]
    fn light_samples() {
        let extent = ChunkExtent::new([0, 0, 0], [6, 6, 6]);
        let mut per = Vec::new();
        for three in [false, true] {
            let table = table(three);
            let kinds = if three {
                OreKinds::three(&table).unwrap()
            } else {
                OreKinds::ONE
            };
            let source = CaveSource::new(7, extent).with_ore_kinds(kinds);
            let world = World::generate(extent, &source, &table);
            let Some((device, queue, adapter)) = reading_device(256 << 20) else {
                return;
            };
            let mut gpu = GpuWorld::with_config(
                &device,
                &queue,
                GpuWorldConfig::new(MirrorWindow::Fixed(world.extent())),
            );
            gpu.set_focus(source.spawn());
            for _ in 0..4 {
                gpu.sync_now(&world, &device, &queue).expect("fits");
            }
            let mut count = std::collections::BTreeMap::<[i32; 3], [u64; 3]>::new();
            for (c, _, list) in debug::emitter_lists(&gpu) {
                let e = count.entry(c.0).or_default();
                for s in list {
                    let k = kinds
                        .ids
                        .iter()
                        .position(|&i| i == s.material())
                        .unwrap_or(1);
                    e[k] += 1;
                }
            }
            let cap = u64::from(GpuWorldConfig::DEFAULT_LIGHT_CHUNK_CAP);
            let over: Vec<_> = count
                .iter()
                .filter(|(_, n)| n.iter().sum::<u64>() > cap)
                .map(|(c, n)| (*c, n.iter().sum::<u64>()))
                .collect();
            let power: std::collections::BTreeMap<[i32; 3], f32> =
                gpu.light_chunks().map(|(c, _, _, p)| (c.0, p)).collect();
            println!(
                "{adapter}: {} kinds: {} emitter chunks, {} samples, over the cap of {cap}: {over:?}",
                if three { "three" } else { "one" },
                count.len(),
                count.values().map(|n| n.iter().sum::<u64>()).sum::<u64>()
            );
            per.push((count, power));
        }
        let (three_count, three_power) = &per[1];
        let (_, one_power) = &per[0];
        let r = svet_render::GpuWorldConfig::DEFAULT_LIGHT_RADIUS;
        let within = |a: [i32; 3], b: [i32; 3]| (0..3).all(|k| (a[k] - b[k]).abs() <= r);
        let share = |power: &std::collections::BTreeMap<[i32; 3], f32>, c: [i32; 3]| {
            let total: f32 = power
                .iter()
                .filter(|(d, _)| within(c, **d))
                .map(|(_, p)| p)
                .sum();
            power.get(&c).copied().unwrap_or(0.0) / total.max(1e-9)
        };
        let mut rows = 0;
        for (c, n) in three_count {
            let beacon_near = three_count
                .iter()
                .any(|(d, m)| m[2] > 0 && d != c && within(*c, *d));
            if n[0] == 0 || n[2] > 0 || !beacon_near {
                continue;
            }
            println!(
                "dim chunk {c:?} ({} dim, {} ore samples): own share of the candidate weight \
                 one {:.4}, three {:.4}",
                n[0],
                n[1],
                share(one_power, *c),
                share(three_power, *c)
            );
            rows += 1;
            if rows == 6 {
                break;
            }
        }
    }
}
