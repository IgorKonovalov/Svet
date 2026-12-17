// `gpu_sun`'s readings, included by `gpu_sun.rs` (kept apart for the file-size cap).

mod reading {
    use super::*;

    /// Plan 0086 Phase 4 bar 3: the baked sky term (ADR-0070) against the ray. Under
    /// `Sky::uniform(1.0)`, filter off, exposure 1, one sky ray, the coarse walk: `world`'s
    /// bricks within two of `brick` baked alone at 256 samples a brick direction (the bake's
    /// face filter), then four frames: the centre pixel's emissive part (`accumulated`, the
    /// store's term with no history) and direct part (the ray's sample where the store holds
    /// no visibility). Returns `(baked, direct)`.
    fn baked_term(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        world: &World,
        cam: &Camera,
        brick: [i32; 3],
    ) -> ([f32; 4], [f32; 4]) {
        let mut gpu = mirror(device, queue, world, None);
        let mut f = frame(device, queue, SIZE, ShadowWalk::Coarse);
        f.set_lighting(Lighting {
            sky_rays: 1,
            ..f.lighting()
        });
        f.set_sky(Some(Sky {
            altitude_zero_z: FLOOR as f32,
            ..Sky::uniform(1.0)
        }));
        let settings = svet_render::BakeSettings {
            round: 64,
            brick_samples: 256,
            probe: svet_render::bake::BakeProbe {
 filter: Some(std::sync::Arc::new(move |v: [i32; 3], _| {
                (0..3).all(|k| (v[k].div_euclid(8) - brick[k]).abs() <= 2)
            })),
 ..Default::default()
 },
            ..svet_render::BakeSettings::default()
        };
        let report = f
            .light_mut().bake_until(
                &mut gpu,
                world,
                world.extent(),
                &settings,
                &mut |_| {},
            )
            .expect("the store fits");
        println!(
            "  bake: {} faces, {} sky rays",
            report.faces, report.sky_rays
        );
        for _ in 0..4 {
            f.render_once(&gpu, cam, &LightSettings::default());
        }
        let at = |t: &wgpu::Texture| {
            let d = svet_render::debug::read_rgba16f(device, queue, t);
            let (w, h) = (t.width() as usize, t.height() as usize);
            d[(h / 2) * w + w / 2]
        };
        (at(svet_render::debug::accumulated(&f)), at(svet_render::debug::direct_accumulated(&f)))
    }

    /// Plan 0086 Phase 4 bar 3: the open floor's baked sky term against `pi` (Plan 0032 Phase 6
    /// bar 2's ray read 3.1406), a wall's outward face in the open against `pi / 2`, the closed
    /// box's floor against 0; each beside the ray's 64-frame mean on the same pixel with no
    /// bake. Printed.
    #[test]
    #[ignore = "reading"]
    fn reads_the_baked_sky_term_against_the_ray() {
        let Some((device, queue)) = device() else {
            return;
        };
        let walls = |p: [i32; 3]| {
            let inside = |k: usize, lo: i32, hi: i32| (lo..hi).contains(&p[k]);
            let outer = inside(0, 100, 140) && inside(1, 100, 140) && inside(2, FLOOR, FLOOR + 30);
            let inner = inside(0, 105, 135) && inside(1, 105, 135) && inside(2, FLOOR, FLOOR + 25);
            let wall = inside(0, 192, 200) && inside(1, 40, 216) && inside(2, FLOOR, FLOOR + 80);
            (outer && !inner) || wall
        };
        let world = floor_world([4, 4, 1], walls);
        let pi = std::f32::consts::PI;
        let rigs = [
            // About 40 voxels ahead of the camera on the open floor.
            (
                "open floor",
                north_at([40.0, 20.0, FLOOR as f32 + 40.0], -45.0),
                [5, 7, 1],
                pi,
            ),
            // The wall's +x face at x 200, looking -x at z FLOOR + 30.
            (
                "wall +x",
                Camera {
                    position: Vec3::new(230.0, 128.0, FLOOR as f32 + 30.0),
                    yaw: std::f32::consts::PI,
                    pitch: 0.0,
                    vfov: 60f32.to_radians(),
                },
                [24, 16, 5],
                pi / 2.0,
            ),
            (
                "closed box",
                north_at([120.0, 110.0, FLOOR as f32 + 12.0], -45.0),
                [15, 14, 1],
                0.0,
            ),
        ];
        for (name, cam, brick, want) in rigs {
            let (baked, direct) = baked_term(&device, &queue, &world, &cam, brick);
            let ray = under_uniform_sky(&device, &queue, &world, &cam);
            println!(
                "{name}: baked {:.4} ({:.4} of the expected {want:.4}), direct with the bake \
                 {:.4}, the ray's 64-frame mean {:.4}",
                baked[1],
                baked[1] / want.max(1e-6),
                direct[1],
                ray[1]
            );
        }
    }

    /// Plan 0032 Phase 6 Step A: a still camera 40 voxels over a 1024 x 1024 rock floor,
    /// looking down at 45 degrees, filter on, the default lighting tier, native 320 x 180 and
    /// FSR 2 at 1.5 to 480 x 270. Under `Sky::uniform(1.0)` at 1, 2 and 4 sky rays, and with
    /// the headlamp and no sky: after 64 settle frames, the mean and the 99th percentile of
    /// the per-pixel change of the displayed image (the largest channel, in levels of 255)
    /// between consecutive frames over 64 frames. The exposure is pinned so the floor's mean
    /// display level is near 118 (mid-grey, 0.18 linear).
    #[test]
    #[ignore = "reading"]
    fn sky_ray_stillness() {
        let Some((device, queue)) = device() else {
            return;
        };
        let world = floor_world([16, 16, 1], |_| false);
        let gpu = mirror(&device, &queue, &world, None);
        let cam = Camera {
            position: Vec3::new(512.0, 400.0, FLOOR as f32 + 40.0),
            yaw: FRAC_PI_2,
            pitch: -45f32.to_radians(),
            vfov: 60f32.to_radians(),
        };
        let run = |rays, fsr, exposure| {
            let mut f = still_frame(&device, &queue, fsr);
            still_change(&device, &queue, &gpu, &cam, &mut f, rays, exposure, 64)
        };
        for fsr in [false, true] {
            let name = if fsr { "FSR 2 at 1.5" } else { "native" };
            for rays in [None, Some(1), Some(2), Some(4)] {
                // Two passes: the second's exposure scales the first's toward level 118 by the
                // display's gamma of 2.2.
                let mut ex = if rays.is_some() { 0.5 } else { 1.0 };
                let (_, _, level) = run(rays, fsr, ex);
                ex *= ((118.0 / level.max(1.0)) as f32).powf(2.2);
                let (mean, p99, level) = run(rays, fsr, ex);
                let what = rays.map_or("the headlamp, no sky".into(), |n| format!("{n} sky rays"));
                println!(
                    "{name}, {what}: exposure {ex:.4}, mean level {level:.1}, change mean {mean:.3}, p99 {p99}"
                );
            }
        }
    }

    /// Plan 0086 Phase 5 bar 3: Plan 0032 Phase 5's 4 x 4 pillar, 30 voxels tall, moved one
    /// voxel a frame along +x across the open floor under `Sky::uniform(1.0)` (an edit a frame,
    /// its box invalidated), the ray forced on: for every lighting pixel the pillar's sky
    /// shadow leaves (its pair mean under 0.9 at frame 32 and its sample open from frame 33 on
    /// within the open band), the frames until the mean reads at least 0.9 of the open floor's.
    /// The distribution, printed.
    #[test]
    #[ignore = "reading"]
    fn reads_the_history_at_a_moving_shadow_edge() {
        let (mut writer, _residency) = floor_world([4, 4, 1], |_| false).into_writer();
        let world = std::sync::Arc::clone(writer.world());
        let x0 = 100i64;
        let pillar = |x: i64, m: MaterialId| {
            EditOp::box_(
                Fixed3([x, 126, i64::from(FLOOR)].map(|v| v * FIXED_ONE)),
                Fixed3([x + 3, 129, i64::from(FLOOR) + 29].map(|v| v * FIXED_ONE)),
                Mode::Fill(m),
            )
        };
        writer.apply(&pillar(x0, ROCK)).expect("resident");
        let cam = looking(
            [120.0, 80.0, FLOOR as f32 + 60.0],
            [120.0, 128.0, FLOOR as f32],
        );
        let hooks = svet_render::settings::LightHooks {
            sky_ray_always: true,
            ..Default::default()
        };
        let mut edit = |i: u32, _: &World| {
            if !(32..64).contains(&i) {
                return None;
            }
            let x = x0 + i64::from(i - 32);
            writer.apply(&pillar(x, AIR)).expect("resident");
            let r = writer.apply(&pillar(x + 1, ROCK)).expect("resident");
            let (min, max) = r.aabb.expect("a change");
            Some([[min.0[0] - 1, min.0[1], min.0[2]], max.0])
        };
        let Some(run) = pair_run(&world, &cam, 128, hooks, &mut edit) else {
            return;
        };
        let n = run[0].0.len();
        let mut frames = Vec::new();
        let mut never = 0;
        for i in 0..n {
            // Shadowed at frame 31 (the pillar still) and open at the end.
            let before = run[31].0[i][0];
            let after = run[127].0[i][0];
            if !(before < 0.9 && after > 0.97) {
                continue;
            }
            // The first frame from which the sample stays open.
            let Some(open) = (32..128)
                .rev()
                .find(|&f| run[f].1[i][0] < 255)
                .map(|f| f + 1)
            else {
                continue;
            };
            if open >= 120 {
                continue;
            }
            match (open..128).find(|&f| run[f].0[i][0] >= 0.9) {
                Some(f) => frames.push(f - open + 1),
                None => never += 1,
            }
        }
        frames.sort_unstable();
        let q = |p: usize| frames.get(frames.len() * p / 100).copied().unwrap_or(0);
        println!(
            "reading: moving pillar: {} pixels the shadow left; frames to 0.9 of open: median {}, \
             p90 {}, max {}, within 12 {}; never {never}",
            frames.len(),
            q(50),
            q(90),
            frames.last().copied().unwrap_or(0),
            frames.iter().filter(|&&f| f <= 12).count()
        );
    }

    /// The slab rig's frame-to-frame change in the penumbra band (Plan 0086 Phase 6's
    /// reading): Plan 0032 Phase 5 bar 3's 16 x 16 slab 20 voxels over the floor, the camera 8
    /// voxels up looking straight down, 128 x 128 internal under FSR 2 at 1.5 to 192 x 192 (6
    /// display pixels a voxel), filter on, the defaults otherwise. Under a zenith sun of
    /// `radius_deg` (`Some`), or the headlamp and no sky (`None`), at manual `exposure`: after 64
    /// settle frames, over 64 frames, the mean and 99th percentile of the display's per-pixel
    /// change (the largest channel, levels of 255) over the band within 1.5 voxels of the
    /// slab's +x edge (x 40) along its middle 12 voxels, and the band's mean green level.
    fn penumbra_band(radius_deg: Option<f32>, exposure: f32) -> Option<(f64, f64, f64)> {
        let (device, queue) = device()?;
        let slab = |p: [i32; 3]| {
            p[2] == FLOOR + 20 && (24..40).contains(&p[0]) && (24..40).contains(&p[1])
        };
        let world = floor_world([1, 1, 1], slab);
        let gpu = mirror(&device, &queue, &world, None);
        let cam = Camera {
            position: Vec3::new(40.0, 32.0, FLOOR as f32 + 8.0),
            yaw: FRAC_PI_2,
            pitch: -FRAC_PI_2 + 1e-4,
            vfov: 2.0 * 2f32.atan(),
        };
        let mut f = Frame::with_sizes(&device, &queue, [128, 128], [192, 192]);
        f.set_upscaler_kind(
            svet_render::settings::UpscalerKind::Fsr2(svet_render::settings::Fsr2Settings::default()),
        );
        f.set_lighting(Lighting {
            lamp: radius_deg.is_none(),
            exposure: Exposure::Manual(exposure),
            sky_rays: 0,
            ..Lighting::default()
        });
        f.set_sky(radius_deg.map(|r| {
            let mut s = sky(dir(90.0, 0.0), dir(-90.0, 0.0), [[1.0; 3], [0.0; 3]]);
            s.sun.angular_radius = r.to_radians();
            s
        }));
        let light = LightSettings::default();
        for _ in 0..64 {
            f.render_once(&gpu, &cam, &light);
        }
        // The band's display pixels: 6 a voxel about the centre (x 40, y 32).
        let band: Vec<usize> = (0..192usize * 192)
            .filter(|&i| {
                let (x, y) = ((i % 192) as f32, (i / 192) as f32);
                let (vx, vy) = (40.0 + (x + 0.5 - 96.0) / 6.0, 32.0 + (y + 0.5 - 96.0) / 6.0);
                (vx - 40.0).abs() <= 1.5 && (26.0..38.0).contains(&vy)
            })
            .collect();
        let read = |f: &Frame| svet_render::debug::read_rgba8(&device, &queue, f.target());
        let mut last = read(&f);
        let level = band
            .iter()
            .map(|&i| f64::from(last[4 * i + 1]))
            .sum::<f64>()
            / band.len() as f64;
        let mut changes = Vec::new();
        for _ in 0..64 {
            f.render_once(&gpu, &cam, &light);
            let now = read(&f);
            for &i in &band {
                let d = (0..3)
                    .map(|k| now[4 * i + k].abs_diff(last[4 * i + k]))
                    .max()
                    .unwrap_or(0);
                changes.push(f64::from(d));
            }
            last = now;
        }
        changes.sort_by(f64::total_cmp);
        let mean = changes.iter().sum::<f64>() / changes.len() as f64;
        Some((mean, changes[changes.len() * 99 / 100], level))
    }

    /// [`penumbra_band`] at an exposure pinned so the band's mean level is near 118 (two
    /// passes, the second scaled by the display's gamma of 2.2): the exposure, then the band's
    /// change mean, p99 and mean level.
    pub(super) fn penumbra_band_pinned(radius_deg: Option<f32>) -> Option<(f32, f64, f64, f64)> {
        let (_, _, level) = penumbra_band(radius_deg, 1.0)?;
        let ex = ((118.0 / level.max(1.0)) as f32).powf(2.2);
        let (mean, p99, level) = penumbra_band(radius_deg, ex)?;
        Some((ex, mean, p99, level))
    }

    /// Plan 0086 Phase 6's reading: the penumbra band's change at 3 degrees (and 5) against
    /// the lamp's on the same floor, each exposure pinned so the band's mean level is near 118
    /// (two passes, the second scaled by the display's gamma of 2.2). Printed.
    #[test]
    #[ignore = "reading"]
    fn the_penumbra_against_the_lamp() {
        for r in [Some(3.0), Some(5.0), None] {
            let Some((ex, mean, p99, level)) = penumbra_band_pinned(r) else {
                return;
            };
            let what = r.map_or("the headlamp, no sky".to_string(), |d| {
                format!("sun {d} degrees")
            });
            println!(
                "reading: penumbra band, {what}: exposure {ex:.4}, mean level {level:.1}, change mean {mean:.3}, p99 {p99}"
            );
        }
    }

    /// The stair of Plan 0086 Phase 13: 64 one-voxel steps up along +x (rock under `z = FLOOR +
    /// clamp(x - 96, 0, 64)`) on a 256 x 256 floor, under a roof slab 4 thick at `FLOOR + 80`
    /// over `y >= 96` (a half-plane, so `+z` and the horizontal differ by design).
    fn stair_world() -> World {
        let f = |p: [i32; 3]| {
            let stair = p[2] < FLOOR + (p[0] - 96).clamp(0, 64);
            let roof = p[1] >= 96 && (FLOOR + 80..FLOOR + 84).contains(&p[2]);
            if p[2] < FLOOR || stair || roof {
                ROCK
            } else {
                AIR
            }
        };
        World::generate(
            ChunkExtent::new([0, 0, 0], [4, 4, 2]),
            &FnSource(f),
            &table(),
        )
    }

    /// Plan 0086 Phase 13 bar 1: a stair reads one slope. `stair_world` baked whole under
    /// `Sky::uniform(1.0)` (the default bake settings), seen from `(60, 64, FLOOR + 70)` toward
    /// `(128, 64, FLOOR + 32)` at 320 x 180, lighting at full resolution, filter off, exposure 1,
    /// one sky ray, after 4 frames: the stored part's mean luminance (`accumulated`, where the
    /// baked sky term lands) over the treads (hits on a `+z` face at a stair's height) and the
    /// risers (on a `-x` face over the floor), their ratio, and the open floor's (`z = FLOOR`,
    /// `x < 90`) under `sky_normal` face and smoothed, each at `sky_bounce` 0 and 0.3. On the
    /// fastest Vulkan adapter (`VK_DRIVER_FILES` picks another).
    #[test]
    #[ignore = "reading"]
    fn reads_a_one_voxel_stairs_slope() {
        let Some((device, queue, adapter)) =
            svet_render::test_support::high_performance_device(64 << 20, wgpu::Features::empty())
        else {
            return;
        };
        println!("reading: reads_a_one_voxel_stairs_slope on {adapter}");
        let world = stair_world();
        let cam = looking(
            [60.0, 64.0, FLOOR as f32 + 70.0],
            [128.0, 64.0, FLOOR as f32 + 32.0],
        );
        for (normal, bounce) in [
            (svet_render::settings::SkyNormal::Face, 0.0),
            (svet_render::settings::SkyNormal::Smoothed, 0.0),
            (svet_render::settings::SkyNormal::Face, 0.3),
            (svet_render::settings::SkyNormal::Smoothed, 0.3),
        ] {
            let mut gpu = mirror(&device, &queue, &world, None);
            let mut f = frame(&device, &queue, [320, 180], ShadowWalk::Full);
            f.set_lighting(Lighting {
                sky_rays: 1,
                sky_normal: normal,
                sky_bounce: bounce,
                ..f.lighting()
            });
            f.set_sky(Some(Sky {
                altitude_zero_z: FLOOR as f32,
                ..Sky::uniform(1.0)
            }));
            f.light_mut().bake_until(
                &mut gpu,
                &world,
                world.extent(),
                &svet_render::BakeSettings::default(),
                &mut |_| {},
            )
            .expect("the store fits");
            for _ in 0..4 {
                f.render_once(&gpu, &cam, &LightSettings::default());
            }
            let acc = svet_render::debug::read_rgba16f(&device, &queue, svet_render::debug::accumulated(&f));
            let hits = svet_render::debug::read_rgba32f(&device, &queue, svet_render::debug::light_hit_positions(&f));
            let (mut tread, mut riser, mut floor) = ((0.0, 0), (0.0, 0), (0.0, 0));
            let on = |x: f32| (x - x.round()).abs() < 1e-3;
            for (a, h) in acc.iter().zip(&hits) {
                if h[3] >= 1.0e30 {
                    continue;
                }
                let l = f64::from(a[1]);
                let add = |s: &mut (f64, u32)| {
                    s.0 += l;
                    s.1 += 1;
                };
                let z = h[2] - FLOOR as f32;
                if on(h[2]) && z > 0.5 && (96.0..161.0).contains(&h[0]) {
                    add(&mut tread);
                } else if on(h[0]) && z > 0.5 && (96.0..161.0).contains(&h[0]) && !on(h[2]) {
                    add(&mut riser);
                } else if on(h[2]) && z.abs() < 1e-3 && h[0] < 90.0 {
                    add(&mut floor);
                }
            }
            let mean = |s: (f64, u32)| s.0 / f64::from(s.1.max(1));
            println!(
                "reading: stair, sky normal {}, bounce {bounce}: tread {:.4} ({} px), riser {:.4} ({} px), ratio {:.3}; open floor {:.4} ({} px)",
                normal.name(),
                mean(tread),
                tread.1,
                mean(riser),
                riser.1,
                mean(tread) / mean(riser).max(1e-9),
                mean(floor),
                floor.1
            );
        }
    }

    /// The exposed `+z` faces (a solid voxel under air) of the record cell of `cell` voxels
    /// holding voxel `v`, as their voxels; with `dug`, only those whose top is under the floor
    /// (the dig's own faces).
    fn cell_up_faces(world: &World, v: [i32; 3], cell: i32, dug: bool) -> Vec<[i32; 3]> {
        let c0 = v.map(|k| k.div_euclid(cell) * cell);
        let solid = |p: [i32; 3]| world.material_at(p).is_some_and(|m| m != AIR);
        let mut out = Vec::new();
        for z in c0[2]..c0[2] + cell {
            for y in c0[1]..c0[1] + cell {
                for x in c0[0]..c0[0] + cell {
                    if solid([x, y, z]) && !solid([x, y, z + 1]) && (!dug || z + 1 < FLOOR) {
                        out.push([x, y, z]);
                    }
                }
            }
        }
        out
    }

    /// The cosine-weighted share of the sky over the `+z` faces `faces` (their voxels; each top
    /// at `z + 1`), by brute force on the CPU: 1024 directions, stratified 32 x 32 over the
    /// cosine-weighted hemisphere, each from a point on one face (the faces taken in turn), walked
    /// through `world`'s voxels by a DDA; a ray that leaves the world's extent or rises past its
    /// top has reached the sky (an absent chunk's column is empty).
    fn brute_aperture(world: &World, faces: &[[i32; 3]]) -> f64 {
        let ext = world.extent();
        let lo = ext.min.0.map(|c| c * 64);
        let hi = ext.max.0.map(|c| c * 64);
        let solid = |p: [i32; 3]| world.material_at(p).is_some_and(|m| m != AIR);
        if faces.is_empty() {
            return f64::NAN;
        }
        let (mut open, mut n) = (0usize, 0usize);
        for i in 0..32 {
            for j in 0..32 {
                let (u1, u2) = ((f64::from(i) + 0.5) / 32.0, (f64::from(j) + 0.5) / 32.0);
                let r = u1.sqrt();
                let phi = std::f64::consts::TAU * u2;
                let d = [r * phi.cos(), r * phi.sin(), (1.0 - u1).sqrt()];
                let f = faces[(i * 32 + j) as usize % faces.len()];
                let (a, b) = (((i * 7 + j * 13) % 32) as f64, ((i * 11 + j * 5) % 32) as f64);
                let o = [
                    f64::from(f[0]) + (a + 0.5) / 32.0,
                    f64::from(f[1]) + (b + 0.5) / 32.0,
                    f64::from(f[2] + 1) + 1e-4,
                ];
                n += 1;
                let mut p = o.map(|x| x.floor() as i32);
                let step = d.map(|x| if x > 0.0 { 1 } else { -1 });
                let mut t_max = [f64::INFINITY; 3];
                let mut t_delta = [f64::INFINITY; 3];
                for k in 0..3 {
                    if d[k].abs() > 1e-12 {
                        let next = if d[k] > 0.0 { f64::from(p[k] + 1) } else { f64::from(p[k]) };
                        t_max[k] = (next - o[k]) / d[k];
                        t_delta[k] = 1.0 / d[k].abs();
                    }
                }
                let hit = loop {
                    if (0..3).any(|k| p[k] < lo[k] || p[k] >= hi[k]) {
                        break false;
                    }
                    if solid(p) {
                        break true;
                    }
                    let k = (0..3).min_by(|&x, &y| t_max[x].total_cmp(&t_max[y])).unwrap_or(2);
                    p[k] += step[k];
                    t_max[k] += t_delta[k];
                };
                open += usize::from(!hit);
            }
        }
        open as f64 / n as f64
    }

    /// [`dug_floor_record`]'s world after the dig, the floor voxel, its record (visibility,
    /// stale) and the landing frame.
    type DugFloor = (std::sync::Arc<World>, [i32; 3], Option<(f32, bool)>, Option<usize>);

    /// The `+z` record the live queue bakes at the floor of `op`'s dig into the dig rig's floor
    /// ([`dig_run`]'s world, queue and frames): the first solid voxel under `(x, y)` after the
    /// dig, its record's visibility [`DIG_READ`] frames after the dig, whether it is stale, and
    /// the frame the dig job landed.
    fn dug_floor_record(op: &EditOp, xy: [i32; 2]) -> Option<DugFloor> {
        let (device, queue) = device()?;
        let (mut writer, _residency) = floor_world([3, 3, 1], |_| false).into_writer();
        let world = std::sync::Arc::clone(writer.world());
        let mut gpu = mirror(&device, &queue, &world, None);
        let mut f = dig_frame(&device, &queue);
        f.light_mut().start_bake_queue(
            &gpu,
            svet_render::bake::queue_settings(),
            svet_render::bake::Slice::DEFAULT,
        );
        f.light_mut().set_bake_coarse(8, 2);
        let cam = dig_camera();
        let mut at_dig = 0;
        let mut landed = None;
        for i in 0..DIG_AT + DIG_READ {
            if i == DIG_AT {
                let r = writer.apply(op).expect("the dig is resident");
                let (a, b) = r.aabb.expect("the dig changed voxels");
                let mut enc = device.create_command_encoder(&Default::default());
                gpu.sync(&world, &mut enc).expect("the mirror fits");
                queue.submit([enc.finish()]);
                f.invalidate(a.0, b.0);
                at_dig = f.light().bake_queue().expect("the queue runs").stats().digs_baked;
            }
            dig_queue_step(&mut f, &mut gpu, &world, &cam);
            f.render_once(&gpu, &cam, &LightSettings::default());
            if i >= DIG_AT
                && landed.is_none()
                && f.light().bake_queue().expect("the queue runs").stats().digs_baked > at_dig
            {
                landed = Some(i);
            }
        }
        let z = (0..FLOOR).rev().find(|&z| world.material_at([xy[0], xy[1], z]).is_some_and(|m| m != AIR))?;
        let v = [xy[0], xy[1], z];
        let h = [xy[0] as f32 + 0.5, xy[1] as f32 + 0.5, (z + 1) as f32, 1.0];
        let rec = up_record(&f, h);
        Some((world, v, rec, landed))
    }

    /// Plan 0094 Phase 7a (6), the hole's reading: on the dig rig's floor (`Sky::uniform(1.0)`,
    /// the live queue), a 10-voxel box carved as `the_sky_ray_runs_only_where_stale`'s dig is
    /// and a radius-5-voxel sphere carved at the floor's surface (the hills are not in this
    /// crate's tests; the flat floor stands in), the stored `+z` visibility of the record cell
    /// holding the dug floor's centre after the landing against [`brute_aperture`] over the same
    /// cell's exposed `+z` faces (the record's own footprint), with the word `geometry` (within
    /// 0.05), `overstated` (the store over the aperture) or `understated`; and the aperture over
    /// the cell's dug faces alone (the hole's floor and steps), printed beside it.
    #[test]
    #[ignore = "reading"]
    fn the_dug_floors_baked_visibility_against_its_aperture() {
        let cell = svet_render::BakeSettings::default().cell as i32;
        let fx = |v: [i32; 3]| Fixed3(v.map(|c| i64::from(c) * FIXED_ONE));
        let center = [(DIG_LO[0] + DIG_HI[0]) / 2, (DIG_LO[1] + DIG_HI[1]) / 2];
        for (name, op) in [
            ("box 10 voxels", EditOp::box_(fx(DIG_LO), fx(DIG_HI), Mode::Carve)),
            (
                "sphere r 5 voxels",
                EditOp::sphere(
                    Fixed3([
                        i64::from(center[0]) * FIXED_ONE + FIXED_ONE / 2,
                        i64::from(center[1]) * FIXED_ONE + FIXED_ONE / 2,
                        i64::from(FLOOR) * FIXED_ONE,
                    ]),
                    5 * FIXED_ONE,
                    Mode::Carve,
                ),
            ),
        ] {
            let Some((world, v, rec, landed)) = dug_floor_record(&op, center) else {
                return;
            };
            let faces = cell_up_faces(&world, v, cell, false);
            let dug = cell_up_faces(&world, v, cell, true);
            let brute = brute_aperture(&world, &faces);
            let dug_aperture = brute_aperture(&world, &dug);
            let word = match rec {
                Some((g, _)) if (f64::from(g) - brute).abs() <= 0.05 => "geometry",
                Some((g, _)) if f64::from(g) > brute => "overstated",
                Some(_) => "understated",
                None => "no record",
            };
            println!(
                "reading: the dug floor, {name}: floor voxel {v:?} (depth {} voxels), cell {cell}; stored +z visibility {:?} (stale {:?}), landed at frame {landed:?}; the cell's {} +z faces' brute-force aperture {brute:.4} over 1024 directions: {word}; its {} dug faces alone {dug_aperture:.4}",
                FLOOR - 1 - v[2],
                rec.map(|r| r.0),
                rec.map(|r| r.1),
                faces.len(),
                dug.len(),
            );
        }
    }
}
