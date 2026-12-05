//! The aerial perspective and the ground mist (ADR-0030): the volume read back after a frame,
//! the composite's media section probed (`media`, `aerial_at`, `mist_depth`), and the meter
//! over hazed hits, and the camera in a sealed box that sees neither medium.
//! Lavapipe, like every render test.

use std::f32::consts::FRAC_PI_2;
use svet_render::test_support::{FrameOnce, FrameSetters};

use svet_render::sky::{Body, Mist, Sky, body_direction};
use svet_render::{
    Camera, Frame, GpuWorld, LightSettings,
    exposure::Exposure,
    glam::Vec3,
    settings::{Fsr2Settings, Lighting, UpscalerKind},
    wgpu,
};
use svet_world::*;

fn device() -> Option<(wgpu::Device, wgpu::Queue)> {
    svet_render::test_support::any_device(16 << 20, wgpu::Features::empty())
}

/// A mirror of `chunks` of a world of voxels `voxel_m` metres on an edge, rock below z 16.
fn floor(device: &wgpu::Device, queue: &wgpu::Queue, chunks: [i32; 3], voxel_m: f32) -> GpuWorld {
    let table: MaterialTable = [Material::named("rock")].into_iter().collect();
    let f = |p: [i32; 3]| if p[2] < 16 { 1 } else { AIR };
    let world = World::generate(ChunkExtent::new([0, 0, 0], chunks), &FnSource(f), &table)
        .with_voxel_size(voxel_m);
    let mut gpu = GpuWorld::new(device, queue, world.extent());
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    gpu.sync(&world, &mut enc).expect("sync");
    queue.submit([enc.finish()]);
    gpu
}

/// The sun 45 degrees up in the south, the moon opposite; altitude 0 at the floor's top.
fn noon() -> Sky {
    let sun = body_direction(0.0, 0.0, 45f32.to_radians());
    Sky {
        altitude_zero_z: 16.0,
        ..Sky::new(Body::sun(sun), Body::moon(sun.map(|c| -c)))
    }
}

/// The camera `up` voxels over the floor of a 1-chunk world's middle, looking south at the
/// horizon (pitch `pitch`).
fn south(up: f32, pitch: f32) -> Camera {
    Camera {
        position: Vec3::new(32.0, 32.0, 16.0 + up),
        yaw: -FRAC_PI_2,
        pitch,
        vfov: 60f32.to_radians(),
    }
}

const EX: f32 = 1e-3;

/// A frame of `size` with no lamp at exposure [`EX`], the aerial perspective `aerial`.
fn frame(device: &wgpu::Device, queue: &wgpu::Queue, size: [u32; 2], aerial: bool) -> Frame {
    let mut f = Frame::new(device, queue, size[0], size[1]);
    f.set_lighting(Lighting {
        lamp: false,
        exposure: Exposure::Manual(EX),
        ..Lighting::default()
    });
    set_aerial(&mut f, aerial);
    f
}

fn set_aerial(f: &mut Frame, aerial: bool) {
    let mut s = f.settings();
    s.aerial = aerial;
    f.apply_settings(&s);
}

/// With the default atmosphere, the camera at altitude 0 (one voxel over the floor, out of
/// the floor's way: the volume ignores hits) and the sun at noon, the volume's transmittance
/// at the view's centre 1 km along the horizon is `exp(-1000 m (rayleigh + mie extinction))`
/// at sea level per channel, (0.98985, 0.98220, 0.96319), mean 0.97842, within 0.002
/// (rgba16float and the interpolation between the slices ending at 0.781 and 1.125 km).
#[test]
fn the_volume_reads_sea_level_extinction_at_a_kilometre() {
    let Some((device, queue)) = device() else {
        return;
    };
    let gpu = floor(&device, &queue, [1, 1, 1], World::DEFAULT_VOXEL_SIZE);
    let mut f = frame(&device, &queue, [64, 36], true);
    f.set_sky(Some(noon()));
    f.render(&gpu, &south(0.0, 0.0), &LightSettings::at_eye());
    let vol = svet_render::debug::aerial_volume(&f).expect("a sky is set");
    let w = vol.width() as usize;
    assert_eq!(
        (w, vol.height()),
        (32 * 32, 32),
        "32 slices of 32 x 32 froxels"
    );
    let texels = svet_render::debug::read_float(&device, &queue, vol);
    // The view's centre, uv 0.5: froxels 15 and 16 across and down, weighted equally.
    let slice = |k: usize| -> f32 {
        let at = |x: usize, y: usize| texels[y * w + 32 * k + x][3];
        (at(15, 15) + at(16, 15) + at(15, 16) + at(16, 16)) / 4.0
    };
    // `aerial_at`'s slice coordinate of 1 km, 32 sqrt(1 / 32), between slices 4 and 5.
    let s = 32.0 * (1.0f32 / 32.0).sqrt();
    let k = s.floor() as usize;
    let t = slice(k - 1) + (slice(k) - slice(k - 1)) * (s - k as f32);
    println!(
        "the volume's transmittance at 1 km: {t} (slices {} and {})",
        slice(k - 1),
        slice(k)
    );
    assert!((t - 0.97842).abs() < 0.002, "{t}");
}

/// The probe: per entry `(t metres, camera altitude metres, exposure, 0)` then `(radiance,
/// 0)`, along the south horizon at the view's centre; out the media section's result with the
/// volume's transmittance at `t`, then the mist's transmittance over `t`.
const PROBE: &str = r"
@group(3) @binding(8) var<storage, read> probe_in: array<vec4<f32>>;
@group(3) @binding(9) var<storage, read_write> probe_out: array<vec4<f32>>;

@compute @workgroup_size(1)
fn probe(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = 2u * gid.x;
    let a = probe_in[i];
    let d = vec3<f32>(0.0, -1.0, 0.0);
    let ap = aerial_at(aerial_in, vec2<f32>(0.5), a.x);
    probe_out[i] = vec4<f32>(media(probe_in[i + 1u].xyz, ap, a.y, d, a.x, a.z, 1.0), ap.a);
    probe_out[i + 1u] = vec4<f32>(exp(-mist_depth(a.y, d.z, a.x)));
}
";

/// Runs [`PROBE`] over `inputs` (`[t, altitude, radiance]`) against the sky uniform, `E_sky`
/// and the volume `frame`'s last encode left, at exposure [`EX`].
fn probe(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    f: &Frame,
    inputs: &[[f32; 5]],
) -> Vec<[[f32; 4]; 2]> {
    use wgpu::util::DeviceExt;
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("media probe"),
        source: wgpu::ShaderSource::Wgsl(svet_render::internals::media_probe_source(PROBE).into()),
    });
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("media probe"),
        layout: None,
        module: &module,
        entry_point: Some("probe"),
        compilation_options: Default::default(),
        cache: None,
    });
    let words: Vec<f32> = inputs
        .iter()
        .flat_map(|i| [i[0], i[1], EX, 0.0, i[2], i[3], i[4], 0.0])
        .collect();
    let input = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("probe in"),
        contents: bytemuck::cast_slice(&words),
        usage: wgpu::BufferUsages::STORAGE,
    });
    let out_bytes = (words.len() * 4) as u64;
    let output = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("probe out"),
        size: out_bytes,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let [trans_lut, _, _] = svet_render::debug::sky_luts(f).expect("a sky is set");
    let vol = svet_render::debug::aerial_volume(f).expect("a sky is set");
    let tex = |t: &wgpu::Texture| t.create_view(&wgpu::TextureViewDescriptor::default());
    let (trans_lut, vol) = (tex(trans_lut), tex(vol));
    let group = |i: u32, entries: &[wgpu::BindGroupEntry<'_>]| {
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("media probe"),
            layout: &pipeline.get_bind_group_layout(i),
            entries,
        })
    };
    let groups = [
        group(
            0,
            &[
                wgpu::BindGroupEntry {
                    binding: 16,
                    resource: svet_render::debug::sky_uniform(f).as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 17,
                    resource: wgpu::BindingResource::TextureView(&trans_lut),
                },
            ],
        ),
        group(1, &[]),
        group(
            2,
            &[
                wgpu::BindGroupEntry {
                    binding: 13,
                    resource: svet_render::debug::sky_irradiance(f).as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 15,
                    resource: wgpu::BindingResource::TextureView(&vol),
                },
            ],
        ),
        group(
            3,
            &[
                wgpu::BindGroupEntry {
                    binding: 8,
                    resource: input.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 9,
                    resource: output.as_entire_binding(),
                },
            ],
        ),
    ];
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    {
        let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
        pass.set_pipeline(&pipeline);
        for (i, g) in groups.iter().enumerate() {
            pass.set_bind_group(i as u32, g, &[]);
        }
        pass.dispatch_workgroups(inputs.len() as u32, 1, 1);
    }
    queue.submit([enc.finish()]);
    let bytes = svet_render::debug::read_buffer(device, queue, &output, 0, out_bytes);
    let v: Vec<f32> = bytemuck::pod_collect_to_vec(&bytes);
    v.chunks(8)
        .map(|c| [[c[0], c[1], c[2], c[3]], [c[4], c[5], c[6], c[7]]])
        .collect()
}

/// A frame of `sky` over the floor with the aerial perspective on, rendered once, for the
/// probe.
fn probed_frame(device: &wgpu::Device, queue: &wgpu::Queue, sky: Sky) -> Frame {
    let gpu = floor(device, queue, [1, 1, 1], World::DEFAULT_VOXEL_SIZE);
    let f = {
        let mut f = frame(device, queue, [64, 36], true);
        f.set_sky(Some(sky));
        f
    };
    f.render(&gpu, &south(1.0, 0.0), &LightSettings::at_eye());
    f
}

/// With the aerial perspective on (no mist), the media section at `t = 0` returns its
/// input radiance exactly, and the volume's transmittance does not rise over 64 distances
/// from 0 to 2 km and ends below where it starts.
#[test]
fn a_hit_at_the_camera_keeps_its_radiance() {
    let Some((device, queue)) = device() else {
        return;
    };
    let f = probed_frame(&device, &queue, noon());
    let c = [0.3, 0.5, 0.7];
    let inputs: Vec<[f32; 5]> = (0..64)
        .map(|i| [2000.0 * i as f32 / 63.0, 0.0, c[0], c[1], c[2]])
        .collect();
    let out = probe(&device, &queue, &f, &inputs);
    assert_eq!(
        out[0][0][..3]
            .iter()
            .map(|v| v.to_bits())
            .collect::<Vec<_>>(),
        c.map(f32::to_bits).to_vec(),
        "t = 0: {:?}",
        out[0][0]
    );
    let t: Vec<f32> = out.iter().map(|o| o[0][3]).collect();
    println!("transmittance from 0 to 2 km: {t:?}");
    assert!(t.windows(2).all(|w| w[1] <= w[0]), "{t:?}");
    assert!(t[63] < t[0], "{t:?}");
}

/// A mist of 10 per km and falloff 5 m at haze 1: on a level ray under its base (50 m, the
/// camera at 0), input radiance 0, the probe reads a transmittance of `exp(-1)` at 100 m and
/// `exp(-3)` at 300 m; 20 m over the base (the camera at 70 m), `exp(-exp(-4))` at 100 m; each
/// within 1e-4.
/// With the mist's density 0 (its other numbers kept) the frame equals the frame with no mist,
/// byte for byte.
#[test]
fn a_level_ray_reads_beer_lambert() {
    let Some((device, queue)) = device() else {
        return;
    };
    let mist = Mist {
        density_per_km: 10.0,
        falloff_m: 5.0,
        base_m: 50.0,
        g: 0.6,
    };
    let f = probed_frame(&device, &queue, Sky { mist, ..noon() });
    let rows = [[100.0, 0.0], [300.0, 0.0], [100.0, 70.0]];
    let want = [(-1f32).exp(), (-3f32).exp(), (-(-4f32).exp()).exp()];
    let out = probe(
        &device,
        &queue,
        &f,
        &rows.map(|[t, h]| [t, h, 0.0, 0.0, 0.0]),
    );
    for ((r, w), o) in rows.iter().zip(want).zip(&out) {
        println!(
            "t {} m at {} m: transmittance {} against {w}",
            r[0], r[1], o[1][0]
        );
        assert!((o[1][0] - w).abs() < 1e-4, "{r:?}: {} against {w}", o[1][0]);
    }
    let gpu = floor(&device, &queue, [1, 1, 1], World::DEFAULT_VOXEL_SIZE);
    let image = |sky: Sky| {
        let mut f = frame(&device, &queue, [64, 36], true);
        f.set_sky(Some(sky));
        f.render(&gpu, &south(1.0, -0.2), &LightSettings::at_eye());
        svet_render::debug::read_rgba8(&device, &queue, f.target())
    };
    let thin = Mist {
        density_per_km: 0.0,
        ..mist
    };
    assert!(
        image(noon())
            == image(Sky {
                mist: thin,
                ..noon()
            })
    );
}

/// The exposures of [`an_enclosed_camera_sees_no_medium`]'s frames: the lamp's walls at 4 m
/// mid-grey in the box; the sunlit floor in the open under clipping (1.6 % of the pixels at
/// 255 with the media off, where the box's exposure clips half the frame).
const BOX_EX: f32 = 0.5;
const OPEN_EX: f32 = 1.0 / 64.0;

/// The world of [`an_enclosed_camera_sees_no_medium`], 2 chunks of 10 cm voxels an edge: with
/// `walls`, a rock box 10 m across, 1 m thick, from voxel 14 to 114 on each axis (hollow from 24
/// to 104), and through its north wall (y 104 to 114) a slot `[half, low]`: x within `half` of
/// 64, z from `low` to the hollow's top (none at `low` 104); without, rock below z 24.
fn sealed(device: &wgpu::Device, queue: &wgpu::Queue, walls: bool, slot: [i32; 2]) -> GpuWorld {
    let table: MaterialTable = [Material::named("rock")].into_iter().collect();
    let [half, low] = slot;
    let f = move |p: [i32; 3]| {
        let cut =
            p[1] >= 104 && (64 - half..64 + half).contains(&p[0]) && (low..104).contains(&p[2]);
        let shell = p.iter().all(|v| (14..114).contains(v))
            && !p.iter().all(|v| (24..104).contains(v))
            && !cut;
        if (walls && shell) || (!walls && p[2] < 24) {
            1
        } else {
            AIR
        }
    };
    let world = World::generate(ChunkExtent::new([0, 0, 0], [2, 2, 2]), &FnSource(f), &table);
    let mut gpu = GpuWorld::new(device, queue, world.extent());
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    gpu.sync(&world, &mut enc).expect("sync");
    queue.submit([enc.finish()]);
    gpu
}

/// A camera at the centre of a sealed hollow box 8 m inside with 1 m walls, lit by the lamp,
/// looking level at the sun 10 degrees up straight ahead, under haze 1000 and a mist of 30 per
/// km and falloff 8 m whose base stands over the roof: the frame (the third, 160 x 90) equals
/// the frame with the aerial perspective off byte for byte, and over half its pixels are lit
/// (a byte over 8), so the bar is not met by a black frame. The same camera and sky over a bare
/// floor 4 m under it: over half the pixels differ from the frame with `aerial` off by more than
/// 2/255.
#[test]
fn an_enclosed_camera_sees_no_medium() {
    let Some((device, queue)) = device() else {
        return;
    };
    let el = 10f32.to_radians();
    let sun = [0.0, -el.cos(), el.sin()];
    let sky = Sky {
        altitude_zero_z: 24.0,
        haze: 1000.0,
        mist: Mist {
            density_per_km: 30.0,
            falloff_m: 8.0,
            base_m: 10.0,
            g: 0.6,
        },
        ..Sky::new(Body::sun(sun), Body::moon(sun.map(|c| -c)))
    };
    let cam = Camera {
        position: Vec3::new(64.0, 64.0, 64.0),
        ..south(0.0, 0.0)
    };
    // The frames with the media on, then off, of one frame at exposure `ex` over `gpu`.
    let images = |gpu: &GpuWorld, ex: f32| {
        let mut f = Frame::new(&device, &queue, 160, 90);
        f.set_lighting(Lighting {
            exposure: Exposure::Manual(ex),
            ..Lighting::default()
        });
        f.set_sky(Some(sky));
        [true, false].map(|aerial| {
            set_aerial(&mut f, aerial);
            for _ in 0..3 {
                f.render(gpu, &cam, &LightSettings::at_eye());
            }
            svet_render::debug::read_rgba8(&device, &queue, f.target())
        })
    };
    let moved = |a: &[u8], b: &[u8]| {
        let n = a
            .chunks(4)
            .zip(b.chunks(4))
            .filter(|(p, q)| (0..3).any(|k| p[k].abs_diff(q[k]) > 2))
            .count();
        n as f64 / (a.len() / 4) as f64
    };
    let [on, off] = images(&sealed(&device, &queue, true, [0, 104]), BOX_EX);
    let lit = on
        .chunks(4)
        .filter(|p| p[..3].iter().any(|&v| v > 8))
        .count() as f64;
    println!(
        "box: {} of {} pixels lit, {:.4} moved by the media",
        lit,
        on.len() / 4,
        moved(&on, &off)
    );
    assert!(
        lit > 0.5 * (on.len() / 4) as f64,
        "the box's walls are lit: {lit}"
    );
    assert!(
        on == off,
        "the box's frame moved by the media: {:.4}",
        moved(&on, &off)
    );
    let [on, off] = images(&sealed(&device, &queue, false, [0, 104]), OPEN_EX);
    let share = moved(&on, &off);
    println!("floor: {share:.4} of the pixels moved by the media");
    assert!(share > 0.5, "{share}");
}

/// The FSR 2 composite's pre-exposed radiance and the meter's tiles of `f` (FSR 2, the noon
/// sky) over `gpu`, a floor of 4 m voxels 2 km across, the camera 40 m up looking 5 degrees
/// down, under `aerial`.
fn metered(
    (device, queue): (&wgpu::Device, &wgpu::Queue),
    gpu: &GpuWorld,
    f: &mut Frame,
    aerial: bool,
) -> (f64, f64) {
    set_aerial(f, aerial);
    let cam = Camera {
        position: Vec3::new(256.0, 448.0, 26.0),
        ..south(10.0, -5f32.to_radians())
    };
    f.render(gpu, &cam, &LightSettings::at_eye());
    let color =
        svet_render::debug::read_float(device, queue, f.fsr2().expect("FSR 2 runs").color_in());
    let log = |c: &[f32; 4]| {
        let y = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
        f64::from((y / EX).max(2f32.powi(-16)).log2().clamp(-16.0, 16.0))
    };
    let composite = color.iter().map(log).sum::<f64>() / color.len() as f64;
    let n = 320usize.div_ceil(8) * 180usize.div_ceil(8);
    let bytes = svet_render::debug::read_buffer(
        device,
        queue,
        svet_render::debug::exposure_tiles(f),
        0,
        16 * n as u64,
    );
    let (mut s, mut count) = (0.0, 0.0);
    for t in bytes.chunks(16) {
        s += f64::from(f32::from_le_bytes(t[0..4].try_into().unwrap()));
        count += f64::from(f32::from_le_bytes(t[4..8].try_into().unwrap()));
    }
    (composite, s / count)
}

/// Over a floor 2 km across at noon, with the aerial perspective on, the meter's mean log2
/// luminance and the read-back composite's (`c / ex`) give mean luminances within 1 % of each
/// other: the media section is metered. The aerial perspective moves the composite's mean
/// (printed against the frame with it off, which the meter equals the same way).
#[test]
fn haze_is_metered() {
    let Some((device, queue)) = device() else {
        return;
    };
    let gpu = floor(&device, &queue, [8, 8, 1], 4.0);
    let mut f = frame(&device, &queue, [320, 180], true);
    f.set_upscaler_kind(UpscalerKind::Fsr2(Fsr2Settings::default()));
    f.set_sky(Some(noon()));
    let (on_c, on_m) = metered((&device, &queue), &gpu, &mut f, true);
    let (off_c, off_m) = metered((&device, &queue), &gpu, &mut f, false);
    println!(
        "aerial on: composite {on_c}, meter {on_m}; off: composite {off_c}, meter {off_m} (mean log2 luminance)"
    );
    assert!(
        (on_c - on_m).abs() < 0.01f64.ln_1p() / std::f64::consts::LN_2,
        "on: {on_c} against {on_m}"
    );
    assert!(
        (off_c - off_m).abs() < 0.01f64.ln_1p() / std::f64::consts::LN_2,
        "off: {off_c} against {off_m}"
    );
    assert!(
        (on_c - off_c).abs() > 1e-3,
        "the aerial perspective moves the image: {on_c} against {off_c}"
    );
}

/// Over the floor of 4 m voxels 2 km across at noon, the camera 26 m up looking 1 degree down
/// (hits out to 2 km), FSR 2's pre-exposed input: the mean over pixels and rgb of the
/// difference between the volume's aerial perspective and the brute-force march's (each
/// pixel's term integrated along its own ray to its hit) is under a tenth of the mean
/// difference the aerial perspective makes, which is above zero. In float: in 8 bits the
/// haze's largest step on this view is 2/255, the harness floor.
#[test]
fn the_volume_agrees_with_the_brute_force_march_over_kilometres() {
    let Some((device, queue)) = device() else {
        return;
    };
    let gpu = floor(&device, &queue, [8, 8, 1], 4.0);
    let cam = Camera {
        position: Vec3::new(256.0, 448.0, 26.0),
        ..south(10.0, -1f32.to_radians())
    };
    let mut f = frame(&device, &queue, [320, 180], true);
    f.set_upscaler_kind(UpscalerKind::Fsr2(Fsr2Settings::default()));
    f.set_sky(Some(noon()));
    let image = |f: &mut Frame| {
        f.render(&gpu, &cam, &LightSettings::at_eye());
        svet_render::debug::read_float(&device, &queue, f.fsr2().expect("FSR 2").color_in())
    };
    let mean_diff = |a: &[[f32; 4]], b: &[[f32; 4]]| {
        let sum: f64 = a
            .iter()
            .zip(b)
            .map(|(p, q)| (0..3).map(|k| f64::from((p[k] - q[k]).abs())).sum::<f64>())
            .sum();
        sum / (3 * a.len()) as f64
    };
    let lut = image(&mut f);
    svet_render::debug::set_aerial_brute_force(&mut f, true);
    let brute = image(&mut f);
    svet_render::debug::set_aerial_brute_force(&mut f, false);
    set_aerial(&mut f, false);
    let none = image(&mut f);
    let (err, haze) = (mean_diff(&lut, &brute), mean_diff(&lut, &none));
    println!("mean difference: the volume against brute force {err:e}, against none {haze:e}");
    assert!(haze > 0.0 && err < 0.1 * haze, "{err} against {haze}");
}

mod reading {
    use super::*;

    /// Plan 0035 brief 5c's table, a reading until the owner's picks: per window arm (its haze
    /// and mist, the eye `h` metres over the mist's base), along a level ray at the view's
    /// centre, the transmittance of the haze (the volume, built at altitude 0) times the
    /// mist's at 30, 100, 300 and 1000 m.
    #[test]
    #[ignore = "reading: the media's transmittance per window arm"]
    fn the_arms_transmittance() {
        let Some((device, queue)) = device() else {
            return;
        };
        let mist = |d: f32, f: f32| Mist {
            density_per_km: d,
            falloff_m: f,
            base_m: 0.0,
            g: 0.6,
        };
        let arms = [
            ("off", 1.0, Mist::default(), 0.0),
            ("canyon haze", 300.0, Mist::default(), 0.0),
            ("dawn mist", 1.0, mist(30.0, 8.0), 2.0),
        ];
        for (name, haze, mist, h) in arms {
            let f = probed_frame(
                &device,
                &queue,
                Sky {
                    haze,
                    mist,
                    ..noon()
                },
            );
            let ts = [30.0, 100.0, 300.0, 1000.0];
            let out = probe(&device, &queue, &f, &ts.map(|t| [t, h, 0.0, 0.0, 0.0]));
            let t: Vec<String> = out
                .iter()
                .map(|o| format!("{:.3}", o[0][3] * o[1][0]))
                .collect();
            println!("reading: {name}: {}", t.join(" "));
        }
    }
}

/// The foot of the hit's ramp in composite.wgsl's `open_weight` (`OPEN_X0`): a hit whose sky
/// share is at or under it takes no medium of its own.
const OPEN_X0: f32 = 0.125;

/// [`a_tunnel_wall_takes_no_medium`]'s slot (`sealed`'s: half its width, its lowest voxel z, up
/// to the hollow's top at 104) and the frame compared.
const SLOT: [i32; 2] = [30, 70];
const SLOT_FRAMES: usize = 48;

/// [`an_enclosed_camera_sees_no_medium`]'s box and sky with a slot 6 m wide and 3.4 m tall cut
/// through the top of the wall behind the camera, so the wall the camera faces sees the sky
/// through it as a tunnel's wall sees its mouth. The sky rays (4 a lighting pixel) feed the
/// visibility pair with the light history on; at the frame compared ([`SLOT_FRAMES`]) the mean
/// sky share of the lighting texels over the frame's middle half of columns (the facing wall)
/// lies between `OPEN_X0 / 4` and `OPEN_X0 / 2`, and the frame equals the frame with the aerial
/// perspective off byte for byte, over half its pixels lit.
#[test]
fn a_tunnel_wall_takes_no_medium() {
    let Some((device, queue)) = device() else {
        return;
    };
    let el = 10f32.to_radians();
    let sun = [0.0, -el.cos(), el.sin()];
    let sky = Sky {
        altitude_zero_z: 24.0,
        haze: 1000.0,
        mist: Mist {
            density_per_km: 30.0,
            falloff_m: 8.0,
            base_m: 10.0,
            g: 0.6,
        },
        ..Sky::new(Body::sun(sun), Body::moon(sun.map(|c| -c)))
    };
    let cam = Camera {
        position: Vec3::new(64.0, 64.0, 64.0),
        ..south(0.0, 0.0)
    };
    let gpu = sealed(&device, &queue, true, SLOT);
    let image = |aerial: bool| {
        let mut f = Frame::new(&device, &queue, 160, 90);
        f.set_lighting(Lighting {
            exposure: Exposure::Manual(BOX_EX),
            light_history: true,
            sky_rays: 4,
            ..Lighting::default()
        });
        f.set_sky(Some(sky));
        set_aerial(&mut f, aerial);
        for _ in 0..SLOT_FRAMES {
            f.render_once(&gpu, &cam, &LightSettings::at_eye());
        }
        let pair = svet_render::debug::visibility_pair(&f);
        let w = pair.width() as usize;
        let texels = svet_render::debug::read_rgba16f(&device, &queue, pair);
        let wall: Vec<f32> = texels
            .chunks(w)
            .flat_map(|row| row[w / 4..3 * w / 4].iter().map(|p| p[0]))
            .collect();
        let largest = texels.iter().map(|p| p[0]).fold(0.0, f32::max);
        let share = wall.iter().sum::<f32>() / wall.len() as f32;
        println!("aerial {aerial}: the wall's share {share:.4}, the largest {largest:.4}");
        let rgba = svet_render::debug::read_rgba8(&device, &queue, f.target());
        (rgba, share)
    };
    let (on, share) = image(true);
    let (off, _) = image(false);
    assert!(
        (OPEN_X0 / 4.0..=OPEN_X0 / 2.0).contains(&share),
        "the facing wall's share {share} lies between X0 / 4 and X0 / 2"
    );
    let lit = on
        .chunks(4)
        .filter(|p| p[..3].iter().any(|&v| v > 8))
        .count();
    let moved = on
        .chunks(4)
        .zip(off.chunks(4))
        .filter(|(p, q)| p != q)
        .count();
    println!("slot: {lit} of {} pixels lit, {moved} moved", on.len() / 4);
    assert!(lit > on.len() / 8, "the box's walls are lit: {lit}");
    assert!(on == off, "the frame moved by the media: {moved} pixels");
}
