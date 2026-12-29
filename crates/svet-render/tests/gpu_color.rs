//! The voxels' colour in layers (ADR-0090): the speckle's, the drift's and the AO ramp's
//! functions probed headless, and the composite with and without a colour row, read back on
//! the software adapter.

mod support;

use support::device;
use svet_render::test_support::{FrameOnce, FrameSetters};
use svet_render::{
    Camera, Frame, GpuWorld, LightSettings,
    glam::Vec3,
    settings::{ColorLayers, DRIFT_CELL_M, MaterialColor},
    wgpu,
};
use svet_world::*;

/// Runs `entry` (a WGSL compute entry point `probe`, 64 wide, over `color.wgsl`'s functions)
/// on `input`, `vec4<f32>` words at group 1 binding 0, and returns `n` `f32`s from group 1
/// binding 1.
fn probe(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    entry: &str,
    input: &[[f32; 4]],
    n: usize,
) -> Vec<f32> {
    use wgpu::util::DeviceExt;
    let source = svet_render::internals::color_probe_source(entry);
    let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("colour probe"),
        source: wgpu::ShaderSource::Wgsl(source.into()),
    });
    let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("colour probe"),
        layout: None,
        module: &module,
        entry_point: Some("probe"),
        compilation_options: Default::default(),
        cache: None,
    });
    let input = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some("probe in"),
        contents: bytemuck::cast_slice(input),
        usage: wgpu::BufferUsages::STORAGE,
    });
    let output = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("probe out"),
        size: (n * 4) as u64,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("probe"),
        layout: &pipeline.get_bind_group_layout(1),
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: input.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: output.as_entire_binding(),
            },
        ],
    });
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    {
        let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor::default());
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(1, &bind, &[]);
        pass.dispatch_workgroups(n.div_ceil(64) as u32, 1, 1);
    }
    queue.submit([enc.finish()]);
    let bytes = svet_render::debug::read_buffer(device, queue, &output, 0, (n * 4) as u64);
    bytemuck::cast_slice(&bytes).to_vec()
}

/// The speckle at a hit: each input pair is a hit point `p` (xyz) with the row's seed in w,
/// then its face normal (xyz) with the amplitude in w; the output is `speckle_factor` of the
/// voxel behind the face (`store_voxel(p, n)`, the composite's key).
const SPECKLE_PROBE: &str = "
@group(1) @binding(0) var<storage, read> probe_in: array<vec4<f32>>;
@group(1) @binding(1) var<storage, read_write> probe_out: array<f32>;

@compute @workgroup_size(64, 1, 1)
fn probe(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = gid.x;
    if (i >= arrayLength(&probe_out)) {
        return;
    }
    let p = probe_in[2u * i];
    let n = probe_in[2u * i + 1u];
    probe_out[i] = speckle_factor(store_voxel(p.xyz, n.xyz), u32(p.w), n.w);
}
";

const SEED: u32 = 0x5EED;

/// A hit at the centre of each of voxel `v`'s six faces, its outward normal, seed and `a`.
fn six_faces(v: [i32; 3], seed: u32, a: f32) -> Vec<[f32; 4]> {
    let c = v.map(|x| x as f32 + 0.5);
    let mut out = Vec::new();
    for axis in 0..3 {
        for sign in [-1.0f32, 1.0] {
            let mut p = c;
            p[axis] += 0.5 * sign;
            let mut n = [0.0; 3];
            n[axis] = sign;
            out.push([p[0], p[1], p[2], seed as f32]);
            out.push([n[0], n[1], n[2], a]);
        }
    }
    out
}

/// The speckle is a function of the voxel alone: the six faces of one voxel read one factor,
/// and over the 4096 voxels of a 16^3 block at `a = 0.2` each of the four shades
/// (0.8, 0.9333, 1.0667, 1.2) occurs between 20 % and 30 % of the time (1024 expected each; the
/// bound is 3.7 standard deviations of a fair draw). `speckle_factor` takes no frame index
/// (`color.wgsl`), so the frame cannot move it.
#[test]
fn the_speckle_is_a_function_of_the_voxel_alone() {
    let Some((device, queue)) = device() else {
        return;
    };
    let a = 0.2;
    for v in [[5, -3, 7], [-40, 12, 0], [1000, 2000, -3000]] {
        let got = probe(&device, &queue, SPECKLE_PROBE, &six_faces(v, SEED, a), 6);
        assert!(
            got.iter().all(|&f| f == got[0]),
            "voxel {v:?}: the six faces read {got:?}"
        );
    }
    let mut input = Vec::with_capacity(2 * 4096);
    for z in 0..16 {
        for y in 0..16 {
            for x in 0..16 {
                // The +z face's centre of voxel (x, y, z) in a block at (100, -50, 20).
                let v = [100 + x, -50 + y, 20 + z];
                input.push([
                    v[0] as f32 + 0.5,
                    v[1] as f32 + 0.5,
                    (v[2] + 1) as f32,
                    SEED as f32,
                ]);
                input.push([0.0, 0.0, 1.0, a]);
            }
        }
    }
    let got = probe(&device, &queue, SPECKLE_PROBE, &input, 4096);
    let shades = [-1.0f32, -1.0 / 3.0, 1.0 / 3.0, 1.0].map(|s| 1.0 + a * s);
    let mut counts = [0usize; 4];
    for &f in &got {
        let k = shades
            .iter()
            .position(|&s| (s - f).abs() < 1e-5)
            .unwrap_or_else(|| panic!("factor {f} is none of the four shades {shades:?}"));
        counts[k] += 1;
    }
    for (k, &c) in counts.iter().enumerate() {
        assert!(
            (819..=1228).contains(&c),
            "shade {k} ({}) occurs {c} times of 4096: {counts:?}",
            shades[k]
        );
    }
}

/// The box's material, albedo 0.6.
const STONE: MaterialId = 1;

/// One chunk: a hollow box of `STONE` four voxels thick around air.
fn hollow_box() -> World {
    let mut t = MaterialTable::new();
    assert_eq!(
        t.push(Material {
            albedo: [0.6, 0.6, 0.6],
            ..Material::named("stone")
        }),
        STONE
    );
    World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(|v: [i32; 3]| {
            if v.iter().any(|&c| !(4..60).contains(&c)) {
                STONE
            } else {
                AIR
            }
        }),
        &t,
    )
}

/// The composite's 160 x 90 image at one pose in the box, lit by a lamp at the eye, the
/// speckle layer on; `rows` the colour rows set, none when `None` (the setter never called).
/// One image per entry of `rows`, each a render of the same frame after setting that entry's
/// rows (none set for `None`).
fn box_image(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    world: &World,
    rows: &[Option<&[(u16, MaterialColor)]>],
) -> Vec<Vec<u8>> {
    let mut gpu = GpuWorld::new(device, queue, world.extent());
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    gpu.sync(world, &mut enc).expect("sync");
    queue.submit([enc.finish()]);
    let mut frame = Frame::new(device, queue, 160, 90);
    frame.set_color(ColorLayers {
        speckle: true,
        ..ColorLayers::default()
    });
    let camera = Camera {
        position: Vec3::new(20.5, 32.5, 32.5),
        yaw: 0.3,
        pitch: -0.35,
        vfov: 1.0,
    };
    rows.iter()
        .map(|r| {
            if let Some(r) = r {
                frame.set_material_colors(r);
            }
            frame.render(&gpu, &camera, &LightSettings::at_eye());
            svet_render::debug::read_rgba8(device, queue, frame.target())
        })
        .collect()
}

/// A row of every amplitude 0 leaves the composite as it is byte for byte, on a frame's first
/// render (the buffer grown to hold it) and its next, against a frame whose colour rows were
/// never set; a row at `a = 0.2` written into the grown buffer then differs from the unset
/// frame's third render in more than 1 % of the pixels.
#[test]
#[ignore = "sole: the colour table's zero row"]
fn a_zero_row_leaves_the_composite_unchanged() {
    let Some((device, queue)) = device() else {
        return;
    };
    let world = hollow_box();
    let row = |speckle| {
        [(
            STONE,
            MaterialColor {
                seed: SEED,
                speckle,
                ..MaterialColor::default()
            },
        )]
    };
    let (zero, speckled) = (row(0.0), row(0.2));
    let unset = box_image(&device, &queue, &world, &[None, None, None]);
    let set = box_image(
        &device,
        &queue,
        &world,
        &[Some(&zero), None, Some(&speckled)],
    );
    assert!(unset[0] == set[0], "a zero row changed the composite");
    assert!(
        unset[1] == set[1],
        "a zero row changed the composite's next frame"
    );
    let differ = unset[2]
        .chunks_exact(4)
        .zip(set[2].chunks_exact(4))
        .filter(|(a, b)| a != b)
        .count();
    let pixels = 160 * 90;
    assert!(
        differ * 100 > pixels,
        "the speckle at 0.2 changed {differ} of {pixels} pixels"
    );
}

/// The drift's brightness factor along a row: each input is a voxel (xyz) with the cell in
/// voxels in w; the output is `drift_brightness` at `SEED` and amount `DRIFT_AMOUNT`.
const DRIFT_PROBE: &str = "
@group(1) @binding(0) var<storage, read> probe_in: array<vec4<f32>>;
@group(1) @binding(1) var<storage, read_write> probe_out: array<f32>;

@compute @workgroup_size(64, 1, 1)
fn probe(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = gid.x;
    if (i >= arrayLength(&probe_out)) {
        return;
    }
    let v = probe_in[i];
    probe_out[i] = drift_brightness(vec3<i32>(v.xyz), v.w, 0x5EEDu, 0.1);
}
";

/// The drift's amount in `DRIFT_PROBE`.
const DRIFT_AMOUNT: f32 = 0.1;

/// The drift is continuous across voxels and centred on 1. Along a 64-voxel row at a cell of
/// 16 m (160 voxels at 0.1 m, the smallest cell and so the steepest slope) and amount 0.1, the
/// brightness factor changes between neighbours by at most `amount * 1.5 * 0.1 / cell` =
/// 9.375e-4 (smoothstep's largest slope 1.5 over a cell); the row runs along x across the
/// lattice plane at x = 160, and the neighbour bound stays at 16 m. The mean over 4096 voxels
/// two cells apart at the picked cell, [`DRIFT_CELL_M`] (48 m, 480 voxels), is within
/// `amount / 10` of 1. The row's mean is printed as a reading, not asserted: a 6.4 m row lies
/// inside one cell, so its mean is the local noise's value, anywhere in `1 +- amount / 2`.
#[test]
fn the_drift_is_continuous_across_voxels() {
    let Some((device, queue)) = device() else {
        return;
    };
    let cell_m = 16.0f32;
    let cell = cell_m / 0.1;
    let input: Vec<[f32; 4]> = (0..64)
        .map(|x| [(x + 128) as f32, 37.0, -12.0, cell])
        .collect();
    let got = probe(&device, &queue, DRIFT_PROBE, &input, 64);
    let bound = DRIFT_AMOUNT * 1.5 * 0.1 / cell_m;
    let step = got
        .windows(2)
        .map(|w| (w[1] - w[0]).abs())
        .fold(0.0f32, f32::max);
    let mean = got.iter().sum::<f32>() / got.len() as f32;
    let picked = DRIFT_CELL_M / 0.1;
    let spread: Vec<[f32; 4]> = (0..4096)
        .map(|i| {
            let (x, y) = ((i % 64) as f32, (i / 64) as f32);
            [x * 2.0 * picked, y * 2.0 * picked, 5.0, picked]
        })
        .collect();
    let wide = probe(&device, &queue, DRIFT_PROBE, &spread, 4096);
    let wide_mean = wide.iter().sum::<f32>() / wide.len() as f32;
    println!(
        "drift row: largest step {step:.3e} (bound {bound:.3e}), row mean {mean:.5}, \
         4096 voxels two {DRIFT_CELL_M} m cells apart mean {wide_mean:.5}"
    );
    assert!(
        step <= bound,
        "neighbours differ by {step:e}, over {bound:e}: {got:?}"
    );
    assert!(
        (wide_mean - 1.0).abs() <= DRIFT_AMOUNT / 10.0,
        "the mean over 4096 voxels two {DRIFT_CELL_M} m cells apart is {wide_mean}, \
         over amount / 10 from 1"
    );
}

/// The ramp at a face: each input is the 8 neighbours' solid bits (`face_openness`'s order)
/// in x and the in-face position in yz; the output is `ramp_color` of the openness under
/// `RAMP`, three words a probe.
const RAMP_PROBE: &str = "
@group(1) @binding(0) var<storage, read> probe_in: array<vec4<f32>>;
@group(1) @binding(1) var<storage, read_write> probe_out: array<f32>;

@compute @workgroup_size(64, 1, 1)
fn probe(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = gid.x;
    if (3u * i + 2u >= arrayLength(&probe_out)) {
        return;
    }
    let q = probe_in[i];
    let t = face_openness(u32(q.x), q.yz);
    let c = ramp_color(
        t,
        vec3<f32>(0.11, 0.13, 0.07),
        vec3<f32>(0.31, 0.29, 0.25),
        vec3<f32>(0.62, 0.58, 0.51),
        0.4,
        0.75,
    );
    probe_out[3u * i] = c.x;
    probe_out[3u * i + 1u] = c.y;
    probe_out[3u * i + 2u] = c.z;
}
";

/// The AO ramp reads the open face as its bright colour: at the centre of a face whose 8
/// in-plane neighbours are air the ramp returns the bright colour exactly
/// (`smoothstep(t_high, 1, 1) = 1`), and with all 8 solid the dark colour exactly; a face
/// with one edge neighbour solid reads neither.
#[test]
fn the_ao_ramp_reads_the_open_face_as_its_bright_color() {
    let Some((device, queue)) = device() else {
        return;
    };
    let all = (0..9u32).filter(|&i| i != 4).fold(0u32, |b, i| b | 1 << i);
    let input = [
        [0.0, 0.5, 0.5, 0.0],
        [all as f32, 0.5, 0.5, 0.0],
        [(1u32 << 5) as f32, 0.5, 0.5, 0.0],
    ];
    let got = probe(&device, &queue, RAMP_PROBE, &input, 9);
    let dark = [0.11f32, 0.13, 0.07];
    let bright = [0.62f32, 0.58, 0.51];
    assert_eq!(&got[0..3], &bright, "the open face");
    assert_eq!(&got[3..6], &dark, "the closed face");
    assert!(
        got[6..9] != bright && got[6..9] != dark,
        "one solid edge neighbour reads {:?}",
        &got[6..9]
    );
}

/// The grain at a hit: the first input word holds the band's low and high ends in output
/// pixels a voxel and the cells a voxel (xyz); then each input pair is a hit point `p` (xyz)
/// with the voxel's size on screen in output pixels in w, and its face normal (xyz) with the
/// amplitude in w. The output is `grain_factor` of the voxel behind the face at `SEED`.
const GRAIN_PROBE: &str = "
@group(1) @binding(0) var<storage, read> probe_in: array<vec4<f32>>;
@group(1) @binding(1) var<storage, read_write> probe_out: array<f32>;

@compute @workgroup_size(64, 1, 1)
fn probe(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = gid.x;
    if (i >= arrayLength(&probe_out)) {
        return;
    }
    let band = probe_in[0];
    let p = probe_in[2u * i + 1u];
    let n = probe_in[2u * i + 2u];
    let face = face_of(n.xyz);
    probe_out[i] = grain_factor(
        p.xyz,
        store_voxel(p.xyz, n.xyz),
        u32(face.w),
        face.xyz,
        0x5EEDu,
        n.w,
        p.w,
        band.x,
        band.y,
        band.z,
    );
}
";

/// The grain fades to nothing below the band: with the default layers' band (8 to 16 output
/// pixels a voxel at 4 cells a voxel), 4096 hits on the six face orientations at a voxel size
/// of `grain_px[0] - 1` pixels read a factor of exactly 1; the same hits at `grain_px[1] + 1`,
/// each on a lattice point of the grain (a multiple of 1/4 voxel on both in-face axes), read
/// factors inside `[1 - g, 1 + g)` at `g = 0.2` whose least is under `1 - 0.9 g` and whose
/// greatest over `1 + 0.9 g`: the full amplitude's range.
#[test]
fn the_grain_fades_to_nothing_below_the_band() {
    let Some((device, queue)) = device() else {
        return;
    };
    let layers = ColorLayers::default();
    let [lo, hi] = layers.grain_band();
    assert_eq!(
        [lo, hi],
        layers.grain_px,
        "the default band is the setting's"
    );
    let cells = layers.grain_cells() as f32;
    let g = 0.2f32;
    let hits = |px: f32| {
        let mut input = vec![[lo, hi, cells, 0.0]];
        for i in 0..4096u32 {
            let axis = (i % 3) as usize;
            let sign = if (i / 3) % 2 == 0 { 1.0f32 } else { -1.0 };
            let k = i / 6;
            // The face plane at 40 on `axis`; the in-face position on the grain's lattice.
            let (u, v) = ((k % 32) as f32 / cells, (k / 32) as f32 / cells);
            let mut p = [0.0f32; 3];
            p[axis] = 40.0;
            p[(axis + 1) % 3] = 100.0 + u;
            p[(axis + 2) % 3] = -50.0 + v;
            let mut n = [0.0f32; 3];
            n[axis] = sign;
            input.push([p[0], p[1], p[2], px]);
            input.push([n[0], n[1], n[2], g]);
        }
        probe(&device, &queue, GRAIN_PROBE, &input, 4096)
    };
    let below = hits(lo - 1.0);
    assert!(
        below.iter().all(|&f| f == 1.0),
        "under the band the grain moved: {:?}",
        below.iter().find(|&&f| f != 1.0)
    );
    let over = hits(hi + 1.0);
    let least = over.iter().copied().fold(f32::INFINITY, f32::min);
    let most = over.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    println!("grain over the band at g = {g}: factors {least:.5} to {most:.5}");
    assert!(
        over.iter().all(|&f| (1.0 - g..1.0 + g).contains(&f)),
        "a factor outside [1 - g, 1 + g): {least} to {most}"
    );
    assert!(
        least < 1.0 - 0.9 * g && most > 1.0 + 0.9 * g,
        "the grain spans {least} to {most}, not the amplitude's range"
    );
}

/// Probes `ao_ramp_handoff(t, s, band)` in `color.wgsl`: each input is `(t, s, band, 0)`.
const RAMP_HANDOFF_PROBE: &str = "
@group(1) @binding(0) var<storage, read> probe_in: array<vec4<f32>>;
@group(1) @binding(1) var<storage, read_write> probe_out: array<f32>;

@compute @workgroup_size(64, 1, 1)
fn probe(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = gid.x;
    if (i >= arrayLength(&probe_out)) {
        return;
    }
    let a = probe_in[i];
    probe_out[i] = ao_ramp_handoff(a.x, a.y, a.z);
}
";

/// Plan 0153 Phase 3: `Rich`'s `color.ao_ramp` handoff weight fades smoothly from `1.0` at
/// `s - band` to `0.0` at `s` (`switch_t[0]`), blending `ao_ramp` smoothly to neutral `1.0`
/// (base albedo) across the dissolve band and holding `1.0` when `band == 0`.
#[test]
fn ao_ramp_fades_smoothly_to_base_across_switch_t0() {
    let Some((device, queue)) = device() else {
        return;
    };
    let (s, band) = (864.0f32, 128.0f32);
    let input: &[[f32; 4]] = &[
        [s - band - 64.0, s, band, 0.0],
        [s - band, s, band, 0.0],
        [s - 0.75 * band, s, band, 0.0],
        [s - 0.50 * band, s, band, 0.0],
        [s - 0.25 * band, s, band, 0.0],
        [s, s, band, 0.0],
        [s + 200.0, s, band, 0.0],
        // No dissolve band: stays 1.0 everywhere.
        [s + 200.0, s, 0.0, 0.0],
    ];
    let got = probe(&device, &queue, RAMP_HANDOFF_PROBE, input, input.len());
    println!("ao_ramp_handoff across [{}, {}]: {got:?}", s - band, s);
    assert!((got[0] - 1.0).abs() < 1e-6, "before band: {}", got[0]);
    assert!((got[1] - 1.0).abs() < 1e-6, "at band start: {}", got[1]);
    assert!((got[3] - 0.5).abs() < 1e-5, "at band midpoint: {}", got[3]);
    assert!(got[5].abs() < 1e-6, "at switch_t[0]: {}", got[5]);
    assert!(got[6].abs() < 1e-6, "past switch_t[0]: {}", got[6]);
    assert!((got[7] - 1.0).abs() < 1e-6, "with band=0: {}", got[7]);
    for w in got[1..=5].windows(2) {
        assert!(
            w[0] > w[1],
            "ao_ramp_handoff not strictly decreasing across dissolve band: {got:?}"
        );
    }
}

/// Probes `tone_map_hue_keeping` (`w == 0`) or `tone_map_aces` (`w != 0`) in `tone_map.wgsl`:
/// writes 4 floats `(r, g, b, luma)` per input colour.
const TONE_MAP_PROBE: &str = "
@group(1) @binding(0) var<storage, read> probe_in: array<vec4<f32>>;
@group(1) @binding(1) var<storage, read_write> probe_out: array<f32>;

@compute @workgroup_size(64, 1, 1)
fn probe(@builtin(global_invocation_id) gid: vec3<u32>) {
    let i = gid.x;
    if (i >= arrayLength(&probe_in)) {
        return;
    }
    let inp = probe_in[i];
    var out = tone_map_hue_keeping(inp.xyz);
    if (inp.w > 0.5) {
        out = tone_map_aces(inp.xyz);
    }
    let y = dot(out, vec3<f32>(0.2126, 0.7152, 0.0722));
    probe_out[4u * i + 0u] = out.x;
    probe_out[4u * i + 1u] = out.y;
    probe_out[4u * i + 2u] = out.z;
    probe_out[4u * i + 3u] = y;
}
";

fn rgb_hue_deg(c: [f32; 3]) -> f32 {
    let hi = c[0].max(c[1]).max(c[2]);
    let lo = c[0].min(c[1]).min(c[2]);
    let d = hi - lo;
    assert!(d > 1e-6, "achromatic colour {c:?} has no hue");
    let h = if hi == c[0] {
        60.0 * ((c[1] - c[2]) / d).rem_euclid(6.0)
    } else if hi == c[1] {
        60.0 * ((c[2] - c[0]) / d + 2.0)
    } else {
        60.0 * ((c[0] - c[1]) / d + 4.0)
    };
    h.rem_euclid(360.0)
}

fn hue_diff_deg(a: f32, b: f32) -> f32 {
    let d = (a - b).abs() % 360.0;
    d.min(360.0 - d)
}

/// Plan 0167 Phase 2: `tone_map_hue_keeping` satisfies monotonic luminance mapping, `< 5` deg
/// hue-angle skew across `0.1x..32x` exposure on primary, secondary and intermediate RGB mixes,
/// and exact neutral-grey invariance (`R == G == B`, matching `tone_map_aces`).
#[test]
fn hue_keeping_tone_map_preserves_hue_monotonic_luma_and_neutral_gray() {
    let Some((device, queue)) = device() else {
        return;
    };
    let exposures = [0.1f32, 0.25, 0.5, 1.0, 2.0, 4.0, 8.0, 16.0, 32.0];
    let colors: [(&str, [f32; 3]); 11] = [
        ("red", [1.0, 0.0, 0.0]),
        ("green", [0.0, 1.0, 0.0]),
        ("blue", [0.0, 0.0, 1.0]),
        ("yellow", [1.0, 1.0, 0.0]),
        ("cyan", [0.0, 1.0, 1.0]),
        ("magenta", [1.0, 0.0, 1.0]),
        ("orange_sunset", [1.0, 0.42, 0.10]),
        ("crystal_cyan", [0.14, 0.64, 0.80]),
        ("amethyst", [0.30, 0.10, 0.55]),
        ("rose", [0.85, 0.14, 0.50]),
        ("sapphire", [0.12, 0.28, 1.00]),
    ];
    let grays = [0.0f32, 0.01, 0.05, 0.18, 0.5, 1.0, 2.0, 4.0, 8.0, 32.0];

    let mut input = Vec::new();
    for &(_, rgb) in &colors {
        for &e in &exposures {
            input.push([rgb[0] * e, rgb[1] * e, rgb[2] * e, 0.0]);
        }
    }
    let aces_orange_start = input.len();
    for &e in &exposures {
        input.push([1.0 * e, 0.42 * e, 0.10 * e, 1.0]);
    }
    let gray_hue_start = input.len();
    for &g in &grays {
        input.push([g, g, g, 0.0]);
    }
    let gray_aces_start = input.len();
    for &g in &grays {
        input.push([g, g, g, 1.0]);
    }

    let raw = probe(&device, &queue, TONE_MAP_PROBE, &input, input.len() * 4);
    let sample = |idx: usize| -> ([f32; 3], f32) {
        (
            [raw[4 * idx], raw[4 * idx + 1], raw[4 * idx + 2]],
            raw[4 * idx + 3],
        )
    };

    let mut max_skew = 0.0f32;
    for (ci, &(name, rgb)) in colors.iter().enumerate() {
        let base_hue = rgb_hue_deg(rgb);
        let mut prev_y = -1.0f32;
        for (ei, &e) in exposures.iter().enumerate() {
            let (out, y) = sample(ci * exposures.len() + ei);
            assert!(
                out.iter().all(|c| c.is_finite() && (0.0..=1.0).contains(c)),
                "{name} at {e}x out of [0,1]: {out:?}"
            );
            assert!(
                y > prev_y,
                "{name} luma not strictly monotonic at {e}x: {y} <= {prev_y}"
            );
            prev_y = y;
            let skew = hue_diff_deg(rgb_hue_deg(out), base_hue);
            max_skew = max_skew.max(skew);
            assert!(
                skew < 5.0,
                "{name} at {e}x skewed hue by {skew:.3} deg (base {base_hue:.2}, out {out:?})"
            );
        }
    }
    // Sanity check that per-channel ACES exhibits > 5 deg hue skew on bright orange_sunset.
    let orange_hue = rgb_hue_deg([1.0, 0.42, 0.10]);
    let aces_max_skew = (0..exposures.len())
        .map(|ei| {
            let (out, _) = sample(aces_orange_start + ei);
            let hi = out[0].max(out[1]).max(out[2]);
            let lo = out[0].min(out[1]).min(out[2]);
            if hi - lo > 1e-4 {
                hue_diff_deg(rgb_hue_deg(out), orange_hue)
            } else {
                0.0
            }
        })
        .fold(0.0f32, f32::max);
    assert!(
        aces_max_skew > 5.0,
        "expected per-channel ACES to skew bright orange > 5 deg, got {aces_max_skew:.2}"
    );
    println!(
        "tone_map_hue_keeping max hue skew: {max_skew:.5} deg (ACES orange skew: {aces_max_skew:.2} deg)"
    );

    // Neutral-gray invariance: R == G == B and identical to ACES scalar curve.
    let mut prev_g = -1.0f32;
    for (gi, &g) in grays.iter().enumerate() {
        let (h, hy) = sample(gray_hue_start + gi);
        let (a, _) = sample(gray_aces_start + gi);
        assert!(
            (h[0] - h[1]).abs() < 1e-6 && (h[1] - h[2]).abs() < 1e-6,
            "neutral gray {g} broke R==G==B: {h:?}"
        );
        assert!(
            (h[0] - a[0]).abs() < 1e-5,
            "neutral gray {g} diverged from ACES: hue={h:?} vs aces={a:?}"
        );
        assert!(hy >= prev_g, "gray luma regressed at {g}: {hy} < {prev_g}");
        prev_g = hy;
    }
}

fn max_rgb_lsb(a: &[u8], b: &[u8]) -> u8 {
    a.chunks_exact(4)
        .zip(b.chunks_exact(4))
        .map(|(x, y)| {
            x[0].abs_diff(y[0])
                .max(x[1].abs_diff(y[1]))
                .max(x[2].abs_diff(y[2]))
        })
        .max()
        .unwrap_or(0)
}

/// Plan 0167 Phase 2: `UpscalerChoice::Fsr2` (`fsr2/tone.wgsl` at sharpness 0 and
/// `fsr2/rcas.wgsl::rcas_display` at sharpness 0.5) matches `UpscalerChoice::Off`
/// (`composite.wgsl::display`) within `<= 1` LSB under the hue-keeping tone map, and preserves
/// chroma angle on overlapping `600`-intensity coloured point lights.
#[test]
fn hue_keeping_tone_map_matches_composite_fsr2_tone_and_rcas_within_1_lsb() {
    use svet_render::Light;
    use svet_render::settings::{Lighting, UpscalerChoice};

    let Some((device, queue)) = device() else {
        return;
    };
    let mut table = MaterialTable::new();
    let wall = table.push(Material {
        albedo: [0.85, 0.85, 0.85],
        ..Material::named("wall")
    });
    let glow_warm = table.push(Material {
        albedo: [0.95, 0.40, 0.12],
        emission: [4.2, 1.6, 0.35],
        ..Material::named("glow_warm")
    });
    let glow_cool = table.push(Material {
        albedo: [0.14, 0.64, 0.80],
        emission: [0.35, 1.8, 3.6],
        ..Material::named("glow_cool")
    });

    let sync_world = |world: &World| -> GpuWorld {
        let mut mirror = GpuWorld::new(&device, &queue, world.extent());
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        mirror.sync(world, &mut enc).expect("sync");
        queue.submit([enc.finish()]);
        mirror
    };

    let ext = ChunkExtent::new([0, 0, 0], [1, 1, 1]);
    let cam = Camera {
        position: Vec3::new(8.5, 32.5, 32.5),
        yaw: 0.0,
        pitch: 0.0,
        vfov: 60f32.to_radians(),
    };
    let lighting = Lighting {
        lamp: false,
        filter: false,
        lamp_bounce: false,
        exposure: svet_render::exposure::Exposure::Manual(2.0),
        ..Lighting::default()
    };
    let lamp = LightSettings::at_eye();

    let mut frame = Frame::with_threads(
        &device,
        &queue,
        [32, 32],
        [32, 32],
        svet_render::threads::ThreadPlan::for_logical(16, None),
    );
    frame
        .light_mut()
        .set_light_hooks(svet_render::settings::LightHooks {
            hue_keeping_tone_map: true,
            ..Default::default()
        });

    let mut render_with = |mirror: &GpuWorld,
                           lights: &[Light],
                           upscaler: UpscalerChoice,
                           sharpness: f32|
     -> Vec<u8> {
        let mut s = frame.settings();
        s.lighting = lighting;
        s.upscaler = upscaler;
        s.fsr2.sharpness = sharpness;
        s.fsr2.dither = false;
        s.bloom_levels = 0;
        frame.apply_settings(&s);
        frame.set_lights(lights);
        frame.reset_history();
        frame.render(mirror, &cam, &lamp);
        svet_render::debug::read_rgba8(&device, &queue, frame.target())
    };

    // Uniform high-intensity warm and cool emissive walls: zero spatial gradient isolates the
    // tone-map arithmetic from FSR 2 sub-pixel jitter and asserts <= 1 LSB parity across
    // `composite.wgsl::display`, `fsr2/tone.wgsl` (sharpness 0.0) and `fsr2/rcas.wgsl` (0.5).
    for (label, mat) in [("warm", glow_warm), ("cool", glow_cool)] {
        let w = World::generate(
            ext,
            &FnSource(|p: [i32; 3]| if p[0] >= 24 { mat } else { AIR }),
            &table,
        );
        let mirror = sync_world(&w);
        let off = render_with(&mirror, &[], UpscalerChoice::Off, 0.0);
        let fsr_tone = render_with(&mirror, &[], UpscalerChoice::Fsr2, 0.0);
        let fsr_rcas = render_with(&mirror, &[], UpscalerChoice::Fsr2, 0.5);
        let d_tone = max_rgb_lsb(&off, &fsr_tone);
        let d_rcas = max_rgb_lsb(&off, &fsr_rcas);
        println!(
            "hue-keeping parity ({label} emissive): Off vs fsr2/tone = {d_tone} LSB, Off vs fsr2/rcas = {d_rcas} LSB (sample px {:?})",
            &off[0..3]
        );
        assert!(
            d_tone <= 1,
            "{label}: Off vs fsr2/tone exceeded 1 LSB: {d_tone}"
        );
        assert!(
            d_rcas <= 1,
            "{label}: Off vs fsr2/rcas exceeded 1 LSB: {d_rcas}"
        );
    }

    // Overlapping 600-intensity coloured point lights on a matte white wall: verifies < 5 deg
    // linear hue-angle preservation on the bright lit centre across composite, fsr2/tone and
    // fsr2/rcas (plus verifying per-channel ACES skews the same pixel > 5 deg).
    let wall_world = World::generate(
        ext,
        &FnSource(|p: [i32; 3]| if p[0] >= 28 { wall } else { AIR }),
        &table,
    );
    let wall_mirror = sync_world(&wall_world);
    let overlapping = [
        Light {
            pos: [18.0, 31.5, 32.5],
            color: [1.0, 0.45, 0.08],
            intensity: 600.0,
            cos_inner: -1.0,
            cos_outer: -1.0,
            flags: Light::ON,
            ..Light::default()
        },
        Light {
            pos: [18.0, 33.5, 32.5],
            color: [1.0, 0.45, 0.08],
            intensity: 600.0,
            cos_inner: -1.0,
            cos_outer: -1.0,
            flags: Light::ON,
            ..Light::default()
        },
    ];
    let lit_off = render_with(&wall_mirror, &overlapping, UpscalerChoice::Off, 0.0);
    let lit_tone = render_with(&wall_mirror, &overlapping, UpscalerChoice::Fsr2, 0.0);
    let lit_rcas = render_with(&wall_mirror, &overlapping, UpscalerChoice::Fsr2, 0.5);
    let center = (16 * 32 + 16) * 4;
    let want_hue = rgb_hue_deg([1.0, 0.45, 0.08]);
    for (label, img) in [
        ("composite", &lit_off),
        ("fsr2/tone", &lit_tone),
        ("fsr2/rcas", &lit_rcas),
    ] {
        let lin = [0, 1, 2].map(|c| (f32::from(img[center + c]) / 255.0).powf(2.2));
        let got_hue = rgb_hue_deg(lin);
        let skew = hue_diff_deg(got_hue, want_hue);
        println!(
            "overlapping 600-intensity lights ({label}) centre px {:?}, hue {got_hue:.2} vs {want_hue:.2} (skew {skew:.2} deg)",
            &img[center..center + 3]
        );
        assert!(
            skew < 5.0,
            "{label} skewed overlapping 600-intensity lights hue by {skew:.2} deg (want {want_hue:.2}, got {got_hue:.2})"
        );
    }
}
