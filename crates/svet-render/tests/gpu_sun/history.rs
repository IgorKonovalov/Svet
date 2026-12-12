// `gpu_sun`'s far staircase bar (Plan 0086 Phase 3), included by `gpu_sun.rs` (kept apart for
// the file-size cap), with the rigs it shares with `mod reading`.

/// Per frame the history counters, then the direct accumulation's luminance and the lighting
/// grid's hit positions.
type FarRun = (Vec<[u32; 4]>, Vec<f32>, Vec<[f32; 4]>);

/// A far frame of `world` at `cam`: 320 x 180 under FSR 2 at 1.5 (480 x 270), half lighting,
/// the store counters on, the key light alone (lamp off, no sky ray, filter on), manual
/// exposure 1, the far rest's light history on (`Lighting::light_history_far`, on in every
/// profile and off in the library's default; the staircase is at the far normal's full weight,
/// where that history runs), the key light's far source `key_far`, `sky`, the stair rules
/// hooked off with `no_stair`; 16
/// frames, then per
/// frame of 64 more the history counters and, at the last, the direct accumulation's
/// luminance and the lighting grid's hit positions.
fn far_run(
    world: &World,
    cam: &Camera,
    sky_: Sky,
    no_stair: bool,
    key_far: svet_render::settings::KeyFar,
) -> Option<FarRun> {
    let (device, queue) = device()?;
    let gpu = mirror(&device, &queue, world, None);
    let mut frame = Frame::with_sizes(&device, &queue, [320, 180], [480, 270]);
    frame.set_upscaler_kind(
        svet_render::settings::UpscalerKind::Fsr2(svet_render::settings::Fsr2Settings::default()),
    );
    frame.set_lighting(Lighting {
        lamp: false,
        exposure: Exposure::Manual(1.0),
        sky_rays: 0,
        light_history_far: true,
        key_far,
        ..Lighting::default()
    });
    frame.light_mut().set_light_hooks(svet_render::settings::LightHooks {
        no_stair,
        ..Default::default()
    });
    frame.light_mut().set_count_store(true);
    frame.set_resolution(LightingResolution::Full);
    // The far normal the bar was written at (the fly-through's default before ADR-0082's 4..8).
    frame.set_look(svet_render::settings::LookSettings {
        far_normal: [2.0, 6.0],
        ..svet_render::settings::LookSettings::default()
    });
    frame.set_sky(Some(sky_));
    let light = LightSettings::default();
    for _ in 0..16 {
        frame.render_once(&gpu, cam, &light);
    }
    let mut counts = Vec::new();
    for _ in 0..64 {
        frame.render_once(&gpu, cam, &light);
        counts.push(frame.light().read_history_rejections());
    }
    let lum = svet_render::debug::read_rgba16f(&device, &queue, svet_render::debug::direct_accumulated(&frame))
        .iter()
        .map(|p| p[3])
        .collect();
    let hits = svet_render::debug::read_rgba32f(&device, &queue, svet_render::debug::light_hit_positions(&frame));
    Some((counts, lum, hits))
}

/// A camera at `eye` looking at `at`.
fn looking(eye: [f32; 3], at: [f32; 3]) -> Camera {
    let d = Vec3::from(at) - Vec3::from(eye);
    Camera {
        position: Vec3::from(eye),
        yaw: d.y.atan2(d.x),
        pitch: (d.z / d.length()).asin(),
        vfov: 60f32.to_radians(),
    }
}

/// One frame of [`pair_run`]: the pair and the visibility sample per lighting pixel.
type PairFrame = (Vec<[f32; 4]>, Vec<[u8; 4]>);

/// [`pair_run`]'s edit: per frame index, the box it changed in the world, if any.
type PairEdit<'a> = dyn FnMut(u32, &World) -> Option<[[i32; 3]; 2]> + 'a;

/// The visibility pair's rig (ADR-0070): `world` mirrored, a frame of SIZE at full lighting
/// resolution with no jitter, filter off, exposure 1, one sky ray, the coarse walk,
/// `hooks`, under `Sky::uniform(1.0)` (no key light). `frames` frames of `cam`, `edit`
/// called before each with the frame's index, the world and the mirror (it returns an edit
/// box to invalidate); per frame, the pair and the visibility sample at every lighting pixel.
fn pair_run(
    world: &World,
    cam: &Camera,
    frames: u32,
    hooks: svet_render::settings::LightHooks,
    edit: &mut PairEdit<'_>,
) -> Option<Vec<PairFrame>> {
    let (device, queue) = device()?;
    let mut gpu = mirror(&device, &queue, world, None);
    let mut f = frame(&device, &queue, SIZE, ShadowWalk::Coarse);
    f.set_lighting(Lighting {
        sky_rays: 1,
        ..f.lighting()
    });
    f.light_mut().set_light_hooks(hooks);
    f.set_sky(Some(Sky {
        altitude_zero_z: FLOOR as f32,
        ..Sky::uniform(1.0)
    }));
    let mut out = Vec::new();
    for i in 0..frames {
        if let Some([min, max]) = edit(i, world) {
            let mut enc =
                device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
            gpu.sync(world, &mut enc).expect("the mirror fits");
            queue.submit([enc.finish()]);
            f.invalidate(min, max);
        }
        f.render_once(&gpu, cam, &LightSettings::default());
        let pair = svet_render::debug::read_rgba16f(&device, &queue, svet_render::debug::visibility_pair(&f));
        let vis = svet_render::debug::read_rgba8(&device, &queue, svet_render::debug::visibility_samples(&f));
        let vis = vis.chunks(4).map(|c| [c[0], c[1], c[2], c[3]]).collect();
        out.push((pair, vis));
    }
    Some(out)
}

/// The centre lighting pixel's index of a SIZE frame.
fn center() -> usize {
    let [w, h] = SIZE.map(|v| v as usize);
    (h / 2) * w + w / 2
}

/// Plan 0086 Phase 3 bar 1: a staircase of 64 one-voxel steps up along +x
/// (rock under `z = FLOOR + clamp(x - 160, 0, 64)` over a 384 x 192 floor) seen from about
/// 175 voxels on its -x side (0.7 pixels a voxel at 320 wide, the far normal's full weight),
/// FSR 2 at 1.5, a still camera, the sun 60 degrees up on its +x side, the key light's
/// per-pixel ray at every distance (`KeyFar::Ray`: under the default the store's estimate
/// answers a face at the far normal's full weight and casts no ray to lift):
/// - the key ray's lift (`set_ray_lift` in `sky_light.wgsl`, off a far hit along the shading
///   normal, stepping out of its own voxel) keeps a stair smaller than a pixel from shading its
///   own tread: the mean key luminance over the stair's pixels against the open floor's (x
///   under 150) is the slope's, `n.L / z.L` with the far normal `(-1, 0, 1) / sqrt 2`, 0.2989,
///   within 0.01 (0.2989 read); with the stair rules hooked off (`no_stair`, the lift with
///   them) the riser above each tread shades it (lit along `1 / tan 60` = 0.42 of its depth)
///   and the ratio is at least 0.05 under the slope's (0.1598 read);
/// - with the lift, the share of the history test's hits whose history reset per frame over 64
///   frames, by cause (printed): no frame resets 1 % of the tested hits. The stair rules'
///   history test changes no count here (a still camera's own-pixel tap skips the material and
///   normal tests, and at the far normal's full weight a tread's and its riser's stored normals
///   agree), so the history bar reads the default alone.
#[test]
#[ignore = "soak"]
fn a_far_staircase_keeps_its_history() {
    let f = |p: [i32; 3]| {
        if p[2] < FLOOR + (p[0] - 160).clamp(0, 64) {
            ROCK
        } else {
            AIR
        }
    };
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [6, 3, 2]),
        &FnSource(f),
        &table(),
    );
    let cam = looking(
        [40.0, 96.0, FLOOR as f32 + 120.0],
        [192.0, 96.0, FLOOR as f32 + 32.0],
    );
    let (el, az) = (60f32, 90f32);
    let s = sky(dir(el, az), dir(-el, az + 180.0), [[1.0; 3], [0.0; 3]]);
    let (l, n) = (Vec3::from(dir(el, az)), Vec3::new(-1.0, 0.0, 1.0).normalize());
    let slope = f64::from(n.dot(l) / l.z);
    let mut ratio = [0.0f64; 2];
    for (arm, no_stair) in [(0, false), (1, true)] {
        let key_far = svet_render::settings::KeyFar::Ray;
        let Some((counts, lum, hits)) = far_run(&world, &cam, s, no_stair, key_far) else {
            return;
        };
        let mean = |sel: &dyn Fn(&[f32; 4]) -> bool| {
            let v: Vec<f64> = lum
                .iter()
                .zip(&hits)
                .filter(|(_, h)| h[3] < 1.0e30 && (24.0..168.0).contains(&h[1]) && sel(h))
                .map(|(l, _)| f64::from(*l))
                .collect();
            (v.iter().sum::<f64>() / v.len().max(1) as f64, v.len())
        };
        let stair = mean(&|h| h[0] > 162.0 && h[0] < 222.0 && h[2] > FLOOR as f32 + 1.5);
        let open = mean(&|h| h[0] < 150.0 && (h[2] - FLOOR as f32).abs() < 1e-2);
        assert!(stair.1 > 0 && open.1 > 0 && open.0 > 0.0, "the stair and the floor are seen");
        ratio[arm] = stair.0 / open.0;
        let t: [u64; 4] = std::array::from_fn(|k| counts.iter().map(|w| u64::from(w[k])).sum());
        let max = counts
            .iter()
            .map(|w| f64::from(w[1] + w[2] + w[3]) / f64::from(w[0].max(1)))
            .fold(0.0, f64::max);
        println!(
            "far staircase, stair rules {}: stair {:.4} over {} px, open floor {:.4} over {} px, ratio {:.4} (slope {slope:.4}); tested {} a frame, reset {:.4} (material {:.4} normal {:.4} other {:.4}), worst frame {max:.4}",
            if no_stair { "off" } else { "on" },
            stair.0,
            stair.1,
            open.0,
            open.1,
            ratio[arm],
            t[0] / 64,
            (t[1] + t[2] + t[3]) as f64 / t[0].max(1) as f64,
            t[1] as f64 / t[0].max(1) as f64,
            t[2] as f64 / t[0].max(1) as f64,
            t[3] as f64 / t[0].max(1) as f64,
        );
        if !no_stair {
            assert!(t[0] > 0, "the staircase is tested");
            assert!(max < 0.01, "the worst frame resets {max:.4} of the tested hits");
        }
    }
    assert!(
        (ratio[0] - slope).abs() <= 0.01,
        "lifted: the stair reads {:.4} of the open floor against the slope's {slope:.4}",
        ratio[0]
    );
    assert!(
        ratio[1] <= slope - 0.05,
        "unlifted: the stair reads {:.4} of the open floor, not under the slope's {slope:.4} by 0.05",
        ratio[1]
    );
}

/// Plan 0086 Phase 5 bar 1, promoted by Plan 0094 Phase 8 (its Phase 5 bar 7): a floor point at
/// the foot of a half-plane roof's edge 20 voxels up (the roof over y >= 512 across the
/// 1024 x 1024 floor), under `Sky::uniform(1.0)`, the ray forced on: the pair's mean at the
/// centre pixel over frames 65 to 128 is within 0.1 of the pixel's own hit rate over the run
/// (0.562 read; the half plane's form factor 0.5 is the jittered footprint's), and its largest
/// frame-to-frame change there is at most the running mean's step at the cap, 1 / 64.
#[test]
fn the_visibility_pairs_mean_holds_still() {
    let roof = |p: [i32; 3]| p[2] == FLOOR + 20 && p[1] >= 512;
    let world = floor_world([16, 16, 1], roof);
    let cam = looking(
        [512.0, 470.0, FLOOR as f32 + 10.0],
        [512.0, 512.0, FLOOR as f32],
    );
    let hooks = svet_render::settings::LightHooks {
        sky_ray_always: true,
        ..Default::default()
    };
    let Some(run) = pair_run(&world, &cam, 128, hooks, &mut |_, _| None) else {
        return;
    };
    let c = center();
    let r: Vec<f32> = run.iter().map(|(p, _)| p[c][0]).collect();
    let rate = run.iter().filter(|(_, v)| v[c][0] > 127).count() as f32 / 128.0;
    let late = &r[64..];
    let mean = late.iter().sum::<f32>() / late.len() as f32;
    let step = late
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0f32, f32::max);
    println!(
        "half-plane edge: hit rate {rate:.3}; pair mean at frame 64 {:.4}, over 65..128 \
         {mean:.4} (0086's tip 0.6167); largest change a frame {step:.4}",
        r[63]
    );
    assert!((mean - rate).abs() <= 0.1, "{mean} against the hit rate {rate}");
    assert!(step <= 1.0 / 64.0, "{step}");
}

/// Plan 0086 Phase 5 bar 2, promoted by Plan 0094 Phase 8 (its Phase 5 bar 8): a floor point
/// under a roof 20 voxels up with a 6 x 6 hole straight above it (the form factor
/// `36 / (400 pi) = 0.029`), the ray forced on: over frames 9 to 128 the pair's mean never
/// exceeds 0.25 with the clamp on; the clamp off and the dark bias (the mean against 0.029)
/// printed (0086's tip 0.1511 and 0.4993). Over the soak line on lavapipe (10.8 s).
#[test]
#[ignore = "soak"]
fn a_rare_hit_is_clamped() {
    let (cx, cy) = (512, 512);
    let roof = move |p: [i32; 3]| {
        p[2] == FLOOR + 20 && !((cx - 3..cx + 3).contains(&p[0]) && (cy - 3..cy + 3).contains(&p[1]))
    };
    let world = floor_world([16, 16, 1], roof);
    let cam = looking(
        [512.0, 480.0, FLOOR as f32 + 10.0],
        [512.0, 512.0, FLOOR as f32],
    );
    let mut largest = [0f32; 2];
    for (k, no_clamp) in [false, true].into_iter().enumerate() {
        let hooks = svet_render::settings::LightHooks {
            sky_ray_always: true,
            no_clamp,
            ..Default::default()
        };
        let Some(run) = pair_run(&world, &cam, 128, hooks, &mut |_, _| None) else {
            return;
        };
        let c = center();
        let tail: Vec<f32> = run[8..].iter().map(|(p, _)| p[c][0]).collect();
        let hits = run.iter().filter(|(_, v)| v[c][0] > 127).count();
        largest[k] = tail.iter().copied().fold(0f32, f32::max);
        let mean = tail.iter().sum::<f32>() / tail.len() as f32;
        println!(
            "6 x 6 hole, clamp {}: {hits} hits in 128 frames; pair over frames 9..128: largest \
             {:.4}, mean {mean:.4} ({:.3} of 0.029)",
            if no_clamp { "off" } else { "on" },
            largest[k],
            mean / 0.029
        );
    }
    assert!(largest[0] <= 0.25, "{}", largest[0]);
}
