//! FSR 2's history on a world with no scene of the testbed's: a cavity carved in solid rock,
//! rendered headless on the software adapter (`test_support::WorldRig`).

use svet_render::test_support::FrameSetters;
use svet_render::test_support::{WorldRig, octa16_normal, project, read_f32_texels};
use svet_render::{Camera, LightSettings, settings::UpscalerKind};
use svet_world::{
    ChunkExtent, EditOp, FIXED_ONE, Material, MaterialTable, Mode, UniformSource, World,
    center_of_voxel,
};

/// FSR 2's internal and output sizes: scale 1.5 to a 384 x 216 output.
const INTERNAL: [u32; 2] = [256, 144];
const OUTPUT: [u32; 2] = [384, 216];

/// The rig under the name the history test reads it by.
type LookRig = WorldRig;

/// Rows 0 (air) and 1..=5, plain, row 3 a rock's albedo: the solid material-3 world of the
/// cavity.
fn look_table() -> MaterialTable {
    let mut t = MaterialTable::new();
    for i in 1..=5u16 {
        let mut m = Material::named(format!("m{i}"));
        if i == 3 {
            m.albedo = [0.42, 0.38, 0.34];
        }
        assert_eq!(t.push(m), i);
    }
    t
}

/// Solid material 3 over chunks `[-2, 2)^3`, carved by a radius-40 sphere centred on voxel
/// `[0, 0, 0]`.
fn cavity_world() -> std::sync::Arc<World> {
    let (mut writer, _residency) = World::generate(
        ChunkExtent::new([-2, -2, -2], [2, 2, 2]),
        &UniformSource(3),
        &look_table(),
    )
    .into_writer();
    let world = std::sync::Arc::clone(writer.world());
    let r = writer
        .apply(&EditOp::sphere(
            center_of_voxel([0, 0, 0]),
            40 * FIXED_ONE,
            Mode::Carve,
        ))
        .expect("the cavity is resident");
    assert!(!r.changed_from.is_empty());
    world
}

/// At the cavity's centre (the centre of voxel `[0, 0, 0]`) looking +x.
fn cavity_camera() -> Camera {
    svet_render::test_support::camera_looking_x([0.5, 0.5, 0.5])
}

/// The cavity at scale 1.5 on the software adapter with FSR 2, lighting at full resolution.
fn cavity_rig() -> Option<LookRig> {
    let mut rig = WorldRig::new(cavity_world(), INTERNAL, OUTPUT, cavity_camera())?;
    rig.frame.set_upscaler_kind(UpscalerKind::Fsr2(
        svet_render::settings::Fsr2Settings::default(),
    ));
    Some(rig)
}

/// The internal pixel whose sample lies nearest output pixel `(x, y)`'s centre in a frame
/// whose rays move by `j` (`View::jitter`, internal pixels).
fn nearest_sample(x: u32, y: u32, j: [f32; 2]) -> usize {
    let c = [x, y];
    let n = [0, 1].map(|k| {
        let center = (c[k] as f32 + 0.5) * INTERNAL[k] as f32 / OUTPUT[k] as f32;
        ((center - j[k]).floor() as i32).clamp(0, INTERNAL[k] as i32 - 1) as usize
    });
    n[1] * INTERNAL[0] as usize + n[0]
}

/// History survives a sideways step: the cavity at scale 1.5, still for 4 frames, then one
/// voxel sideways; on the next frame the accumulate pass's history weight (`1 - fAlpha`) is
/// above 0 in at least 95 % of the output pixels whose hit surface did not change (the nearest
/// sample's hit reprojected into the frame before lands on a hit of the same material, a
/// normal within 0.99 and 1.5 voxels).
#[test]
fn a_sideways_step_keeps_fsr2s_history() {
    let Some(mut rig) = cavity_rig() else {
        return;
    };
    rig.frame
        .fsr2_mut()
        .expect("FSR mode")
        .set_debug(&rig.device, true);
    let light = LightSettings::default();
    let mut camera = cavity_camera();
    for _ in 0..4 {
        rig.frame.render_once(&rig.gpu, &camera, &light);
    }
    let read_hits = |rig: &LookRig, camera: &svet_render::Camera| {
        (
            svet_render::debug::read_rgba32f(
                &rig.device,
                &rig.queue,
                svet_render::debug::hit_positions(&rig.frame),
            ),
            svet_render::debug::read_rgba16u(
                &rig.device,
                &rig.queue,
                svet_render::debug::hit_records(&rig.frame),
            ),
            svet_render::debug::input_views(&rig.frame.params(&rig.gpu, camera, &light))[0],
        )
    };
    let (pos0, info0, view0) = read_hits(&rig, &camera);
    let (_, right, _) = camera.basis();
    camera.position += right;
    rig.frame.render_once(&rig.gpu, &camera, &light);
    let (pos1, info1, view1) = read_hits(&rig, &camera);
    let weight = read_f32_texels(
        &rig.device,
        &rig.queue,
        rig.frame.fsr2().unwrap().history_weight(),
    );
    let (mut same, mut kept) = (0usize, 0usize);
    for y in 0..OUTPUT[1] {
        for x in 0..OUTPUT[0] {
            let i = nearest_sample(x, y, view1.jitter);
            if info1[i][3] & 1 == 0 {
                continue;
            }
            let p = [pos1[i][0], pos1[i][1], pos1[i][2]];
            let Some(q) = project(&view0, p) else {
                continue;
            };
            // The previous frame's pixel whose jittered sample lies nearest.
            let k = [0, 1].map(|c| q[c] - f64::from(view0.jitter[c]));
            if k[0] < 0.0
                || k[1] < 0.0
                || k[0] >= f64::from(INTERNAL[0])
                || k[1] >= f64::from(INTERNAL[1])
            {
                continue;
            }
            let k = k[1] as usize * INTERNAL[0] as usize + k[0] as usize;
            let (n0, n1) = (
                octa16_normal(info0[k][0], info0[k][1]),
                octa16_normal(info1[i][0], info1[i][1]),
            );
            let dist = (0..3)
                .map(|c| (pos0[k][c] - p[c]).powi(2))
                .sum::<f32>()
                .sqrt();
            let unchanged = info0[k][3] & 1 == 1
                && info0[k][2] == info1[i][2]
                && (0..3).map(|c| n0[c] * n1[c]).sum::<f32>() >= 0.99
                && dist <= 1.5;
            if unchanged {
                same += 1;
                kept += usize::from(weight[(y * OUTPUT[0] + x) as usize] > 0.0);
            }
        }
    }
    let share = kept as f64 / same.max(1) as f64;
    println!(
        "sideways step: {kept} of {same} unchanged output pixels keep history ({:.2} %)",
        share * 100.0
    );
    assert!(same > 0 && share >= 0.95, "{:.2} %", share * 100.0);
}

/// Plan 0149 Phase 5: FSR 2 `NaN` guards across `depth_clip.wgsl` (all-sky 9-tap depth
/// divergence + zero-color reactive similarity), `lock.wgsl` (`min_luma == 0`), and `rcas.wgsl`
/// (pure-black `[0, 0, 0]` and unit-white `[1, 1, 1]` flat patches under sharpening).
#[test]
fn fsr2_nan_guards_handle_all_sky_and_black_white_rcas_patches() {
    use svet_render::exposure::Exposure;
    use svet_render::settings::{Fsr2Settings, Lighting, ToneMap};
    use svet_world::FnSource;

    let Some((device, queue)) =
        svet_render::test_support::any_device(32 << 20, svet_render::wgpu::Features::empty())
    else {
        return;
    };
    let mut table = MaterialTable::new();
    let mut dark = Material::named("dark");
    dark.albedo = [0.0, 0.0, 0.0];
    table.push(dark);
    let mut white = Material::named("white");
    white.albedo = [1.0, 1.0, 1.0];
    white.emission = [1.0, 1.0, 1.0];
    table.push(white);

    let build_gpu = |voxel: fn([i32; 3]) -> u16| {
        let world = World::generate(
            ChunkExtent::new([0, 0, 0], [1, 1, 1]),
            &FnSource(voxel),
            &table,
        );
        let mut gpu = svet_render::GpuWorld::new(&device, &queue, world.extent());
        let mut enc =
            device.create_command_encoder(&svet_render::wgpu::CommandEncoderDescriptor::default());
        gpu.sync(&world, &mut enc).expect("sync");
        queue.submit([enc.finish()]);
        gpu
    };

    let sky_gpu = build_gpu(|_| svet_world::AIR);
    let black_gpu = build_gpu(|p| if p[0] > 40 { 1 } else { svet_world::AIR });
    let white_gpu = build_gpu(|p| if p[0] > 40 { 2 } else { svet_world::AIR });

    let cam = svet_render::test_support::camera_looking_x([16.0, 32.0, 32.0]);
    let light = LightSettings::default();

    let assert_all_finite = |label: &str, frame: &svet_render::Frame| {
        let fsr = frame.fsr2().expect("FSR 2 runs");
        for (name, tex) in [
            ("color_in", fsr.color_in()),
            ("prepared", fsr.prepared()),
            ("upscaled0", fsr.upscaled(0)),
            ("upscaled1", fsr.upscaled(1)),
        ] {
            let px = svet_render::debug::read_float(&device, &queue, tex);
            assert!(
                px.iter().all(|c| c.iter().all(|v| v.is_finite())),
                "{label}: non-finite texel in {name}"
            );
        }
    };

    // 1. All-sky world: every 3x3 depth_clip neighbourhood is 9 sky taps and lock sees 0 luma.
    let mut frame = svet_render::Frame::with_sizes(&device, &queue, [32, 24], [48, 36]);
    frame.set_lighting(Lighting {
        lamp: false,
        exposure: Exposure::Manual(1.0),
        tone_map: ToneMap::Identity,
        ..Lighting::default()
    });
    frame.set_upscaler_kind(UpscalerKind::Fsr2(Fsr2Settings {
        sharpness: 0.8,
        dither: false,
        ..Fsr2Settings::default()
    }));
    for _ in 0..3 {
        frame.render_once(&sky_gpu, &cam, &light);
    }
    assert_all_finite("all-sky", &frame);
    let sky_out = svet_render::debug::read_rgba8(&device, &queue, frame.target());
    assert!(
        sky_out.chunks(4).all(|p| p[..3] == [0, 0, 0]),
        "all-sky with no sky uniform must remain black (no NaN)"
    );

    // 2. Pure-black wall with an edit box triggering `masks_sum > 0` in `depth_clip`
    //    (`max_len_sq == 0`) and pure-black flat RCAS (`mx4 == 0`).
    frame.invalidate([40, 0, 0], [63, 63, 63]);
    for _ in 0..3 {
        frame.render_once(&black_gpu, &cam, &light);
    }
    assert_all_finite("pure-black-rcas", &frame);
    let black_out = svet_render::debug::read_rgba8(&device, &queue, frame.target());
    assert!(
        black_out.chunks(4).all(|p| p[..3] == [0, 0, 0]),
        "pure-black RCAS patch must stay [0, 0, 0]"
    );

    // 3. Unit-white emissive wall (`[1, 1, 1]` under identity tone map and Manual(1.0)),
    //    triggering `mn4 == 1` (`4 * mn4 - 4 == 0`) in RCAS.
    for _ in 0..3 {
        frame.render_once(&white_gpu, &cam, &light);
    }
    assert_all_finite("unit-white-rcas", &frame);
    let white_out = svet_render::debug::read_rgba8(&device, &queue, frame.target());
    assert!(
        white_out.chunks(4).all(|p| p[..3] == [255, 255, 255]),
        "unit-white RCAS patch must stay [255, 255, 255]"
    );
}
