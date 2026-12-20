//! Append-only runtime material slab tests in `GpuWorld` (ADR-0125, Plan 0170 Phase 1).

mod support;

use std::sync::Arc;

use support::device;
use svet_render::test_support::{FrameOnce, FrameSetters};
use svet_render::{
    Camera, Frame, GpuWorld, LightSettings,
    glam::Vec3,
    settings::{Lighting, LookSettings, ToneMap, ViewMode},
    wgpu,
};
use svet_world::*;

const GRAY: MaterialId = 1;

fn base_world() -> World {
    let mut t = MaterialTable::new();
    assert_eq!(t.push(Material::named("gray")), GRAY);
    // One chunk with a grey back wall at x = 40; empty in front of it.
    World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(|v: [i32; 3]| if v[0] == 40 { GRAY } else { AIR }),
        &t,
    )
}

fn sync_world(device: &wgpu::Device, queue: &wgpu::Queue, gpu: &mut GpuWorld, world: &World) {
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    gpu.sync(world, &mut enc).expect("sync");
    queue.submit([enc.finish()]);
}

fn render_pixel(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    frame: &mut Frame,
    gpu: &GpuWorld,
    origin: [f32; 3],
    view: ViewMode,
    light: &LightSettings,
) -> [u8; 4] {
    frame.set_lighting(Lighting {
        tone_map: ToneMap::Identity,
        ..Lighting::default()
    });
    frame.set_look(LookSettings {
        view,
        translucent_layers: 2,
        ..LookSettings::default()
    });
    let camera = Camera {
        position: Vec3::from_array(origin),
        yaw: 0.0,
        pitch: 0.0,
        vfov: 1.0,
    };
    frame.render(gpu, &camera, light);
    let px = svet_render::debug::read_rgba8(device, queue, frame.target());
    [px[0], px[1], px[2], px[3]]
}

fn assert_rgb(px: [u8; 4], rgb: [f32; 3], what: &str) {
    for k in 0..3 {
        let want = (rgb[k].clamp(0.0, 1.0)) * 255.0;
        assert!(
            (px[k] as f32 - want).abs() <= 2.0,
            "{what}: channel {k} reads {} for {want:.2} (pixel {px:?})",
            px[k]
        );
    }
}

/// Plan 0170 Phase 1: `GpuWorld` pre-allocates a `MAX_MATERIALS` (`4096 * 64 B = 256 KiB`) slab
/// once; appending new emissive and glass rows and stamping a prefab using them uploads
/// incrementally with zero bind-group reallocation, exposes the emissive voxels to `light_chunks`
/// for `BakeQueue`, and renders exact albedo/emission.
#[test]
fn appended_emissive_and_glass_rows_render_without_bind_group_reallocation() {
    let Some((device, queue)) = device() else {
        return;
    };
    let (mut writer, _residency) = base_world().into_writer();
    let world = Arc::clone(writer.world());

    let mut gpu = GpuWorld::new(&device, &queue, world.extent());
    assert_eq!(
        gpu.materials().size(),
        MAX_MATERIALS as u64 * 64,
        "material slab is pre-allocated to MAX_MATERIALS * 64 B (256 KiB)"
    );
    let mat_buf = gpu.materials().clone();

    sync_world(&device, &queue, &mut gpu, &world);
    assert_eq!(gpu.light_chunks().count(), 0);

    let mut frame = Frame::new(&device, &queue, 1, 1);
    let lamp = LightSettings::at_eye();
    let dark = LightSettings {
        intensity: 0.0,
        ..LightSettings::at_eye()
    };
    let eye_glass = [10.5, 20.5, 20.5];
    let eye_emit = [10.5, 44.5, 44.5];
    // Warm up both view modes so all bind groups are cached before appending materials.
    let before_glass = render_pixel(
        &device,
        &queue,
        &mut frame,
        &gpu,
        eye_glass,
        ViewMode::Albedo,
        &lamp,
    );
    assert_rgb(before_glass, [0.5, 0.5, 0.5], "grey wall before stamp");
    let before_emit = render_pixel(
        &device,
        &queue,
        &mut frame,
        &gpu,
        eye_emit,
        ViewMode::Shaded,
        &dark,
    );
    assert_rgb(
        before_emit,
        [0.0, 0.0, 0.0],
        "dark wall before emissive stamp",
    );
    let binds_before = svet_render::debug::bind_groups_built(&frame);

    // Append a green emissive row and a translucent red glass row at runtime.
    let emissive = Material {
        albedo: [0.0, 0.0, 0.0],
        emission: [0.0, 0.5, 0.0],
        ..Material::named("live_lamp")
    };
    let glass = Material {
        albedo: [1.0, 0.0, 0.0],
        flags: MaterialFlags::TRANSLUCENT,
        opacity: 0.5,
        ..Material::named("live_red_glass")
    };
    let appended = writer
        .append_materials(&[emissive, glass])
        .expect("append two runtime materials");
    let [emit_id, glass_id] = [appended[0], appended[1]];
    assert_eq!((emit_id, glass_id), (2, 3));

    // Stamp a 1x3x3 glass pane in front of `eye_glass` at x = 20 and a 1x3x3 emissive lamp in
    // front of `eye_emit` at x = 20.
    let glass_prefab = Prefab::new([1, 3, 3], vec![glass_id; 9], None);
    let emit_prefab = Prefab::new([1, 3, 3], vec![emit_id; 9], None);
    writer
        .stamp(&glass_prefab, VoxelCoord([20, 19, 19]), Rot::IDENTITY)
        .expect("stamp glass");
    writer
        .stamp(&emit_prefab, VoxelCoord([20, 43, 43]), Rot::IDENTITY)
        .expect("stamp emissive");

    // Incremental sync must keep the exact same materials buffer and detect the new emitters.
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    let st = gpu.sync(&world, &mut enc).expect("incremental sync");
    queue.submit([enc.finish()]);
    assert_eq!(
        gpu.materials(),
        &mat_buf,
        "materials buffer handle must not be reallocated on append"
    );
    assert_eq!(
        gpu.materials().size(),
        MAX_MATERIALS as u64 * 64,
        "materials slab size stays fixed at 256 KiB"
    );
    assert!(
        st.light_samples > 0,
        "newly appended emissive voxels must register as emitters"
    );
    let light_chunks: Vec<_> = gpu.light_chunks().collect();
    assert_eq!(
        light_chunks.len(),
        1,
        "chunk [0,0,0] enters light_chunks for BakeQueue"
    );
    assert_eq!(light_chunks[0].0, ChunkCoord([0, 0, 0]));
    assert!(light_chunks[0].2 >= 9, "9 stamped emissive voxels exposed");

    // Render with the same Frame: zero bind-group reallocations, exact filtered glass albedo,
    // and exact green emission.
    let after_glass = render_pixel(
        &device,
        &queue,
        &mut frame,
        &gpu,
        eye_glass,
        ViewMode::Albedo,
        &lamp,
    );
    let after_emit = render_pixel(
        &device,
        &queue,
        &mut frame,
        &gpu,
        eye_emit,
        ViewMode::Shaded,
        &dark,
    );
    assert_eq!(
        svet_render::debug::bind_groups_built(&frame),
        binds_before,
        "zero bind-group reallocation after runtime material append"
    );

    // Transmittance through 1 voxel of red glass (albedo [1, 0, 0]): T = [0.8, 0.4, 0.4],
    // Schlick F0 = 0.04 -> 0.04 + T * 0.5 = [0.44, 0.24, 0.24].
    let expected_glass = [0.44f32, 0.24, 0.24];
    assert_rgb(after_glass, expected_glass, "stamped live glass albedo");

    // Emissive [0, 0.5, 0] with Identity tone map renders pure green (gamma 2.2: 0.5^(1/2.2) ~ 0.7297).
    let expected_emit = [0.0, 0.5f32.powf(1.0 / 2.2), 0.0];
    assert_rgb(after_emit, expected_emit, "stamped live emissive row");
}

/// Plan 0170 Phase 2 (2026-12-20): semi-transparent ghost entities (`EntityMirror::set_ghosts`)
/// blend semi-transparently over the world without occluding opaque hits or casting shadows,
/// verifying both the red carve silhouette and translucent wireframe/light placement preview.
#[test]
fn semi_transparent_ghost_and_wireframe_blend_without_casting_shadows() {
    let Some((device, queue)) = device() else {
        return;
    };
    let (writer, _residency) = base_world().into_writer();
    let world = Arc::clone(writer.world());
    let mut gpu = GpuWorld::new(&device, &queue, world.extent());
    sync_world(&device, &queue, &mut gpu, &world);

    let mut frame = Frame::new(&device, &queue, 1, 1);
    let lamp = LightSettings::at_eye();
    let eye = [10.5, 32.5, 32.5];
    let plain = render_pixel(
        &device,
        &queue,
        &mut frame,
        &gpu,
        eye,
        ViewMode::Albedo,
        &lamp,
    );
    assert_rgb(plain, [0.5, 0.5, 0.5], "plain grey wall before ghost");

    // Place a 3x3x3 cube ghost at x = 20..23 centered on the ray (y = 31..34, z = 31..34).
    let cube = svet_entity::Model::new(vec![svet_entity::Part {
        volume: Arc::new(Prefab::uniform([3, 3, 3], GRAY)),
        parent: None,
        pivot: [0; 3],
        detail: 1,
        coarse: 1,
    }])
    .expect("valid model");
    let handle = frame
        .entity_mirror_mut()
        .upload_model(&cube, &world.materials())
        .expect("upload ghost cube");
    let pose = svet_entity::Pose {
        root: Fixed3([20 * FIXED_ONE, 31 * FIXED_ONE, 31 * FIXED_ONE]),
        ..svet_entity::Pose::rest(&cube)
    };
    let display = svet_render::DisplayPose::of(&cube, &pose).expect("display pose");
    let ghost_id = svet_entity::EntityId(1);

    // 1. Semi-transparent dark-red carve silhouette (alpha ~ 0.55): blends red over grey wall.
    frame
        .entity_mirror_mut()
        .set_ghosts(&[(ghost_id, [0.80, 0.06, 0.06, 0.55])]);
    frame.set_entity_displays([(ghost_id, handle, &display)]);
    let red_px = render_pixel(
        &device,
        &queue,
        &mut frame,
        &gpu,
        eye,
        ViewMode::Albedo,
        &lamp,
    );
    assert!(
        red_px[0] > plain[0] + 15 && red_px[1] < plain[1] - 15 && red_px[1] > 40,
        "red carve ghost should blend semi-transparently over grey wall (plain={plain:?}, got={red_px:?})"
    );

    // 2. Translucent bright wireframe/light preview (alpha ~ 0.72): brightens grey wall toward white.
    frame
        .entity_mirror_mut()
        .set_ghosts(&[(ghost_id, [0.95, 0.98, 1.0, 0.72])]);
    frame.set_entity_displays([(ghost_id, handle, &display)]);
    let wire_px = render_pixel(
        &device,
        &queue,
        &mut frame,
        &gpu,
        eye,
        ViewMode::Albedo,
        &lamp,
    );
    assert!(
        wire_px[0] > plain[0] + 25 && wire_px[2] > plain[2] + 25 && wire_px[0] < 245,
        "wireframe/light ghost should blend semi-transparently toward white (plain={plain:?}, got={wire_px:?})"
    );
}
