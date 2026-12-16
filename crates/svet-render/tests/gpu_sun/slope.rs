// A stair's baked sky record against the frame's sky rays (ADR-0070): both draw one sky ray
// (light.wgsl's `sky_ray`), about the face's 27-count gradient normal and lifted a voxel along
// it, so a one-voxel stair's record reads its slope and the rays at the same faces read the same.

use std::ops::Range;

/// The stairs' top over the floor, in voxels.
const STAIR_RISE: i32 = 32;

/// The stairs' world, 192 x 256 x 128 voxels: on the floor a one-voxel staircase of 1 in 2 over
/// y `[16, 80)` and one of 1 in 1 over y `[112, 240)`, each rising along +x from x 64 to a plateau
/// [`STAIR_RISE`] up; with `roof`, a roof slab 4 thick at `FLOOR + 64` over `y >= 192` (a
/// half-plane: the 1 in 1's far end lies under it).
fn slope_world(roof: bool) -> World {
    let f = move |p: [i32; 3]| {
        let run = (p[0] - 64).max(0);
        let top = if (16..80).contains(&p[1]) {
            (run / 2).min(STAIR_RISE)
        } else if (112..240).contains(&p[1]) {
            run.min(STAIR_RISE)
        } else {
            0
        };
        let roofed = roof && p[1] >= 192 && (FLOOR + 64..FLOOR + 68).contains(&p[2]);
        if p[2] < FLOOR + top || roofed {
            ROCK
        } else {
            AIR
        }
    };
    World::generate(
        ChunkExtent::new([0, 0, 0], [3, 4, 2]),
        &FnSource(f),
        &table(),
    )
}

/// One view of [`slope_world`]: the stair's pixels as treads (`+z` faces) and risers (`-x`
/// faces) inside `x` and `y` and between a cell's height off the floor and off the plateau (so
/// no record cell holds the floor's or the plateau's faces), each with its stored sky term (the
/// baked record's, `accumulated`'s green) and the rays' (the visibility pair's mean times
/// `E_sky`'s green, the mean over `REF_FRAMES` frames) and the hit's `y`.
struct SlopeView {
    tread: Vec<(f64, f64, f32)>,
    riser: Vec<(f64, f64, f32)>,
}

/// The frames the rays' reference averages.
const REF_FRAMES: u32 = 64;

/// [`SlopeView`] for camera `cam` over the stair pixels inside `x` and `y`: the record from
/// `baked` (rendered 4 frames after its bake, one sky ray where no record is), the reference
/// from `rays` (no bake, LightHooks::sky_ray_always, MAX_SKY_RAYS rays a frame).
fn slope_view(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    gpu: &GpuWorld,
    [baked, rays]: [&mut Frame; 2],
    cam: &Camera,
    x: Range<f32>,
    y: Range<f32>,
) -> SlopeView {
    let on = |v: f32| (v - v.round()).abs() < 1e-3;
    // 0 not a stair face, 1 a tread, 2 a riser.
    let class = |h: [f32; 4]| -> u8 {
        let z = h[2] - FLOOR as f32;
        if h[3] >= 1.0e30 || !x.contains(&h[0]) || !y.contains(&h[1]) {
            return 0;
        }
        if !(8.0..(STAIR_RISE - 8) as f32).contains(&z) {
            return 0;
        }
        if on(h[2]) {
            1
        } else if on(h[0]) && !on(h[1]) {
            2
        } else {
            0
        }
    };
    rays.reset_history();
    let mut sum: Vec<f64> = Vec::new();
    let mut hits0: Vec<[f32; 4]> = Vec::new();
    for k in 0..REF_FRAMES {
        rays.render_once(gpu, cam, &LightSettings::default());
        let hits = debug::read_rgba32f(device, queue, debug::light_hit_positions(rays));
        let vis = debug::read_rgba8(device, queue, debug::visibility_samples(rays));
        let pair = debug::read_rgba16f(device, queue, debug::visibility_pair(rays));
        if k == 0 {
            hits0 = hits.clone();
            sum = vec![0.0; hits.len()];
        }
        for i in 0..hits.len() {
            assert_eq!(hits[i], hits0[i], "the hit moved at pixel {i}");
            assert!(class(hits[i]) == 0 || vis[4 * i + 3] > 127, "no ray at pixel {i}");
            sum[i] += f64::from(pair[i][0]);
        }
    }
    let bytes = debug::read_buffer(device, queue, debug::sky_irradiance(rays), 0, 96);
    let e_up = f64::from(f32::from_le_bytes([bytes[84], bytes[85], bytes[86], bytes[87]]));
    baked.reset_history();
    for _ in 0..4 {
        baked.render_once(gpu, cam, &LightSettings::default());
    }
    let hits = debug::read_rgba32f(device, queue, debug::light_hit_positions(baked));
    let acc = debug::read_rgba16f(device, queue, debug::accumulated(baked));
    let vis = debug::read_rgba8(device, queue, debug::visibility_samples(baked));
    let mut view = SlopeView {
        tread: Vec::new(),
        riser: Vec::new(),
    };
    for i in 0..hits.len() {
        let c = class(hits0[i]);
        if c == 0 {
            continue;
        }
        assert_eq!(hits[i], hits0[i], "the hit moved at pixel {i}");
        assert!(vis[4 * i + 3] <= 127, "a sky ray at a baked face, pixel {i}");
        let pair = (
            f64::from(acc[i][1]),
            sum[i] / f64::from(REF_FRAMES) * e_up,
            hits0[i][1],
        );
        if c == 1 {
            view.tread.push(pair);
        } else {
            view.riser.push(pair);
        }
    }
    view
}

/// The means of a [`SlopeView`] class's (record, reference) pairs whose hit's `y` is in `y`, and
/// the count.
fn slope_means(pairs: &[(f64, f64, f32)], y: Range<f32>) -> (f64, f64, usize) {
    let kept: Vec<_> = pairs.iter().filter(|p| y.contains(&p.2)).collect();
    let n = kept.len().max(1) as f64;
    (
        kept.iter().map(|p| p.0).sum::<f64>() / n,
        kept.iter().map(|p| p.1).sum::<f64>() / n,
        kept.len(),
    )
}

/// [`slope_world`] (with `roof`) mirrored, baked whole at the default bake settings under
/// `Sky::uniform(1.0)`, and the two frames [`slope_view`] reads, at 128 x 72: full light
/// resolution, filter off, exposure 1, the full shadow walk.
struct SlopeRig {
    device: wgpu::Device,
    queue: wgpu::Queue,
    gpu: GpuWorld,
    baked: Frame,
    rays: Frame,
}

impl SlopeRig {
    fn new(roof: bool) -> Option<Self> {
        const VIEW: [u32; 2] = [128, 72];
        let (device, queue) = device()?;
        let world = slope_world(roof);
        let mut gpu = mirror(&device, &queue, &world, None);
        let uniform = Sky {
            altitude_zero_z: FLOOR as f32,
            ..Sky::uniform(1.0)
        };
        let mut baked = frame(&device, &queue, VIEW, ShadowWalk::Full);
        baked.set_lighting(Lighting {
            sky_rays: 1,
            ..baked.lighting()
        });
        baked.set_sky(Some(uniform));
        baked
            .light_mut()
            .bake_until(
                &mut gpu,
                &world,
                world.extent(),
                &svet_render::BakeSettings::default(),
                &mut |_| {},
            )
            .expect("the store fits");
        // The light pass draws a sky sample only where the temporal pass takes a light
        // history (shade.wgsl's `sky_sample_read`): the far rest's history on and the far
        // normal's weight 1 at every pixel.
        let mut rays = frame(&device, &queue, VIEW, ShadowWalk::Full);
        rays.set_look(svet_render::settings::LookSettings {
            far_normal: [1000.0, 2000.0],
            ..rays.look()
        });
        rays.set_lighting(Lighting {
            sky_rays: svet_render::settings::MAX_SKY_RAYS,
            light_history_far: true,
            ..rays.lighting()
        });
        rays.set_sky(Some(uniform));
        rays.light_mut()
            .set_light_hooks(svet_render::settings::LightHooks {
                sky_ray_always: true,
                ..Default::default()
            });
        Some(Self {
            device,
            queue,
            gpu,
            baked,
            rays,
        })
    }

    fn view(&mut self, eye: [f32; 3], at: [f32; 3], x: Range<f32>, y: Range<f32>) -> SlopeView {
        slope_view(
            &self.device,
            &self.queue,
            &self.gpu,
            [&mut self.baked, &mut self.rays],
            &looking(eye, at),
            x,
            y,
        )
    }
}

/// The smooth slope's irradiance under `Sky::uniform(1.0)`, `pi (1 + c) / 2`, at a slope normal
/// of z `c`.
fn smooth_slope(c: f64) -> f64 {
    std::f64::consts::PI * (1.0 + c) / 2.0
}

/// Plan 0033 brief 11g bar 2: a slope's record reads its slope. [`slope_world`] with no roof, per
/// stair and per class (the treads' pixels, the risers'): the stored sky term's mean is within
/// 3 % of the rays' (the same pixels, no bake, `sky_ray_always`, MAX_SKY_RAYS rays, a 64-frame
/// mean), and the rays' within 5 % of the smooth slope's `pi (1 + c) / 2` (`c` the slope normal's
/// z: 1 in 2 `0.8944`, 1 in 1 `0.7071`). About 15 s on lavapipe: over the soak line.
#[test]
#[ignore = "soak"]
fn a_stairs_record_reads_its_slope() {
    let Some(mut rig) = SlopeRig::new(false) else {
        return;
    };
    let z = FLOOR as f32;
    let mut bad = Vec::new();
    for (name, c, eye, at, x, y) in [
        (
            "1 in 2",
            2.0 / 5f64.sqrt(),
            [24.0, 48.0, z + 40.0],
            [100.0, 48.0, z + 16.0],
            64.0..128.0,
            24.0..72.0,
        ),
        (
            "1 in 1",
            0.5f64.sqrt(),
            [30.0, 176.0, z + 44.0],
            [80.0, 176.0, z + 16.0],
            64.0..96.0,
            120.0..232.0,
        ),
    ] {
        let v = rig.view(eye, at, x, y);
        let want = smooth_slope(c);
        for (class, k) in [("treads", &v.tread), ("risers", &v.riser)] {
            let (rec, reference, n) = slope_means(k, f32::MIN..f32::MAX);
            println!(
                "{name} {class}: record {rec:.4}, rays {reference:.4} ({:.4} of it), slope {want:.4} (rays {:.4} of it), {n} px",
                rec / reference,
                reference / want
            );
            if n < 100 || (rec / reference - 1.0).abs() > 0.03 || (reference / want - 1.0).abs() > 0.05 {
                bad.push(format!("{name} {class}"));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}

/// Plan 0033 brief 11g bar 3: shadowed faces, by place. [`slope_world`] with its roof, whose edge
/// lies at y 192 across the 1 in 1: per class (treads, risers), over the view's stair pixels in
/// y `[176, 240)`, the stored sky term's mean is within 3 % of the rays' (as in
/// [`a_stairs_record_reads_its_slope`]); and in each bin of 8 voxels (a record cell) along y, the
/// record's mean lies within the range of the rays' means of that bin and its neighbours, widened
/// by 0.03 of the smooth slope's open value: the record is the rays' profile at the store's
/// footprint (a cell's mean, read bilinear). Pixels are picked by place, never by the reference's
/// value.
#[test]
#[ignore = "soak"]
fn a_shadowed_stairs_record_reads_its_rays() {
    const BIN: f32 = 8.0;
    const Y: Range<f32> = 176.0..240.0;
    let Some(mut rig) = SlopeRig::new(true) else {
        return;
    };
    let z = FLOOR as f32;
    let open = smooth_slope(0.5f64.sqrt());
    let v = rig.view([30.0, 176.0, z + 44.0], [80.0, 204.0, z + 16.0], 64.0..96.0, Y);
    let mut bad = Vec::new();
    for (class, k) in [("treads", &v.tread), ("risers", &v.riser)] {
        let (rec, reference, n) = slope_means(k, Y);
        println!(
            "1 in 1 {class} across the roof's edge: record {rec:.4}, rays {reference:.4} ({:.4} of it), {n} px",
            rec / reference
        );
        if n < 100 || (rec / reference - 1.0).abs() > 0.03 {
            bad.push(format!("{class} whole view"));
        }
        let bins: Vec<_> = (0..((Y.end - Y.start) / BIN) as usize)
            .map(|b| {
                let lo = Y.start + b as f32 * BIN;
                slope_means(k, lo..lo + BIN)
            })
            .collect();
        for (b, &(rec, reference, n)) in bins.iter().enumerate() {
            let near = &bins[b.saturating_sub(1)..(b + 2).min(bins.len())];
            let near = near.iter().filter(|m| m.2 > 0).map(|m| m.1);
            let lo = near.clone().fold(f64::MAX, f64::min) - 0.03 * open;
            let hi = near.fold(f64::MIN, f64::max) + 0.03 * open;
            let y0 = Y.start + b as f32 * BIN;
            println!(
                "  {class} y [{y0}, {}): record {rec:.4} ({:.3} of open), rays {reference:.4} ({:.3} of open), range [{lo:.4}, {hi:.4}], {n} px",
                y0 + BIN,
                rec / open,
                reference / open
            );
            if n > 0 && !(lo..=hi).contains(&rec) {
                bad.push(format!("{class} y {y0}"));
            }
        }
    }
    assert!(bad.is_empty(), "{bad:?}");
}
