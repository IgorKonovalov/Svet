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
        exposure: svet_render::exposure::Exposure::Manual(1.0),
        lamp_bounce: false,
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

    // ADR-0121 transmittance through 1 voxel of red glass (albedo [1, 0, 0], opacity 0.5):
    // density = mix(0.25, 1.25, 0.5) = 0.75,
    // T = pow(clamp(albedo, 0.02, 0.98), 0.75) = [0.98496, 0.05318, 0.05318];
    // Schlick F0 = 0.04 -> 0.04 + T * 0.5 = [0.53248, 0.06659, 0.06659].
    let density = 0.25f32 + (1.25 - 0.25) * 0.5;
    let expected_glass = [1.0f32, 0.0, 0.0].map(|a| 0.04 + 0.5 * a.clamp(0.02, 0.98).powf(density));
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

/// Builds a 12-part wireframe bounding-box entity matching `frame_model` (`size <= 64`).
fn wireframe_box_model(size: [u32; 3], mat: MaterialId) -> svet_entity::Model {
    let mut parts = Vec::with_capacity(12);
    for axis in 0..3 {
        let (a, b) = ((axis + 1) % 3, (axis + 2) % 3);
        for (ea, eb) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let mut dims = [1; 3];
            dims[axis] = size[axis];
            let mut at = [0; 3];
            at[a] = ea * (size[a] - 1);
            at[b] = eb * (size[b] - 1);
            parts.push(svet_entity::Part {
                volume: Arc::new(Prefab::uniform(dims, mat)),
                parent: None,
                pivot: at.map(|v| -(v as i32) * FIXED_ONE as i32),
                detail: 1,
                coarse: 1,
            });
        }
    }
    svet_entity::Model::new(parts).expect("12-edge wireframe model")
}

/// Plan 0170 Phase 3b: 12-edge placement wireframe bounding boxes render as crisp ~1–2 px
/// translucent hairlines at both near (`t = 10`) and medium (`t = 30`) distances, leaving the
/// interior of each 1-voxel edge bar transparent to the grey wall behind it.
#[test]
fn wireframe_bounding_box_edges_render_as_thin_hairlines_at_near_and_mid_range() {
    let Some((device, queue)) = device() else {
        return;
    };
    let (writer, _residency) = base_world().into_writer();
    let world = Arc::clone(writer.world());
    let mut gpu = GpuWorld::new(&device, &queue, world.extent());
    sync_world(&device, &queue, &mut gpu, &world);

    let w = 128u32;
    let h = 128u32;
    let mut frame = Frame::new(&device, &queue, w, h);
    frame.set_lighting(Lighting {
        exposure: svet_render::exposure::Exposure::Manual(1.0),
        lamp_bounce: false,
        tone_map: ToneMap::Identity,
        ..Lighting::default()
    });
    frame.set_look(LookSettings {
        view: ViewMode::Albedo,
        translucent_layers: 2,
        ..LookSettings::default()
    });

    let wire = wireframe_box_model([5, 5, 5], GRAY);
    let handle = frame
        .entity_mirror_mut()
        .upload_model(&wire, &world.materials())
        .expect("upload 12-edge wireframe box");
    let pose = svet_entity::Pose {
        root: Fixed3([20 * FIXED_ONE, 30 * FIXED_ONE, 30 * FIXED_ONE]),
        ..svet_entity::Pose::rest(&wire)
    };
    let display = svet_render::DisplayPose::of(&wire, &pose).expect("display pose");
    let wire_id = svet_entity::EntityId(2);
    frame
        .entity_mirror_mut()
        .set_ghosts(&[(wire_id, [0.92, 0.96, 1.0, 0.68])]);
    frame.set_entity_displays([(wire_id, handle, &display)]);

    let lamp = LightSettings::at_eye();
    let px_at = |buf: &[u8], col: u32, row: u32| -> [u8; 4] {
        let i = ((row * w + col) * 4) as usize;
        [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
    };

    // Near distance (`t = 10` voxels to front face at x = 20): a 1-voxel bar spans ~12 px, while
    // the thinned hairline spans only ~1–3 px right at the outer edge (`y = 30.0` / `y = 35.0`).
    let near_cam = Camera {
        position: Vec3::new(10.0, 32.5, 32.5),
        yaw: 0.0,
        pitch: 0.0,
        vfov: 1.0,
    };
    frame.render(&gpu, &near_cam, &lamp);
    let near_img = svet_render::debug::read_rgba8(&device, &queue, frame.target());
    let mid_row = h / 2;
    let center = px_at(&near_img, w / 2, mid_row);
    assert_rgb(center, [0.5, 0.5, 0.5], "hollow box center shows grey wall");

    // Scan left half of middle row across the front vertical edge (`y = 30.0`, col ~34) and
    // verify the edge is thin (1..=3 brightened pixels) rather than a ~12 px solid bar.
    let left_edge_hits: Vec<u32> = (28..44)
        .filter(|&col| {
            let p = px_at(&near_img, col, mid_row);
            p[0] > center[0] + 25 && p[2] > center[2] + 25 && p[0] < 248
        })
        .collect();
    assert!(
        !left_edge_hits.is_empty() && left_edge_hits.len() <= 3,
        "near front vertical edge should be a crisp 1..=3 px translucent hairline (hits at cols {left_edge_hits:?})"
    );
    // Interior of the 1-voxel edge bar (`y = 30.5`, col ~40) must remain unoccluded grey wall.
    let bar_interior = px_at(&near_img, 40, mid_row);
    assert_rgb(
        bar_interior,
        [0.5, 0.5, 0.5],
        "interior of 1-voxel edge bar passes through to grey wall",
    );

    // Medium distance (`t = 30` voxels to front face at x = 20): edge stays visible (1..=3 px)
    // without vanishing.
    let mid_cam = Camera {
        position: Vec3::new(-10.0, 32.5, 32.5),
        yaw: 0.0,
        pitch: 0.0,
        vfov: 1.0,
    };
    frame.render(&gpu, &mid_cam, &lamp);
    let mid_img = svet_render::debug::read_rgba8(&device, &queue, frame.target());
    let mid_center = px_at(&mid_img, w / 2, mid_row);
    assert_rgb(
        mid_center,
        [0.5, 0.5, 0.5],
        "mid-range center shows grey wall",
    );
    let mid_left_hits: Vec<u32> = (50..60)
        .filter(|&col| {
            let p = px_at(&mid_img, col, mid_row);
            p[0] > mid_center[0] + 25 && p[2] > mid_center[2] + 25 && p[0] < 248
        })
        .collect();
    assert!(
        !mid_left_hits.is_empty() && mid_left_hits.len() <= 3,
        "mid-range vertical edge should remain visible as a 1..=3 px hairline (hits at cols {mid_left_hits:?})"
    );
}

/// Builds an 8-corner wireframe bounding-box entity matching `frame_parts` (`size > 64`,
/// `CORNER_ARM = 32`).
fn wireframe_corner_box_model(size: [u32; 3], mat: MaterialId) -> svet_entity::Model {
    const CORNER_ARM: u32 = 32;
    let arm = size.map(|v| v.min(CORNER_ARM));
    let mut parts = Vec::with_capacity(8);
    for c in 0..8u32 {
        let side = [0, 1, 2].map(|k| (c >> k) & 1);
        let corner = [0, 1, 2].map(|k| side[k] * (arm[k] - 1));
        let volume = Prefab::from_fn(arm, |l| {
            let on = (0..3).filter(|&k| l[k] == corner[k]).count();
            (on >= 2).then_some(mat)
        });
        let at = [0, 1, 2].map(|k| side[k] * (size[k] - arm[k]));
        parts.push(svet_entity::Part {
            volume: Arc::new(volume),
            parent: None,
            pivot: at.map(|v| -(v as i32) * FIXED_ONE as i32),
            detail: 1,
            coarse: 1,
        });
    }
    svet_entity::Model::new(parts).expect("8-corner wireframe model")
}

/// Plan 0170 Phase 3b: 8-corner wireframe bounding boxes for `> 64` structures (`32 x 32 x 32`
/// corner parts matching `frame_parts`) render outer corner edges as crisp 1..=3 px translucent
/// hairlines while leaving the interior of each 1-voxel corner arm transparent to the wall behind.
#[test]
fn wireframe_large_box_8_corners_render_as_thin_hairlines() {
    let Some((device, queue)) = device() else {
        return;
    };
    let (writer, _residency) = base_world().into_writer();
    let world = Arc::clone(writer.world());
    let mut gpu = GpuWorld::new(&device, &queue, world.extent());
    sync_world(&device, &queue, &mut gpu, &world);

    let w = 128u32;
    let h = 128u32;
    let mut frame = Frame::new(&device, &queue, w, h);
    frame.set_lighting(Lighting {
        exposure: svet_render::exposure::Exposure::Manual(1.0),
        lamp_bounce: false,
        tone_map: ToneMap::Identity,
        ..Lighting::default()
    });
    frame.set_look(LookSettings {
        view: ViewMode::Albedo,
        translucent_layers: 2,
        ..LookSettings::default()
    });

    let wire = wireframe_corner_box_model([80, 80, 80], GRAY);
    let handle = frame
        .entity_mirror_mut()
        .upload_model(&wire, &world.materials())
        .expect("upload 8-corner wireframe box");
    let pose = svet_entity::Pose {
        root: Fixed3([20 * FIXED_ONE, 30 * FIXED_ONE, 30 * FIXED_ONE]),
        ..svet_entity::Pose::rest(&wire)
    };
    let display = svet_render::DisplayPose::of(&wire, &pose).expect("display pose");
    let wire_id = svet_entity::EntityId(3);
    frame
        .entity_mirror_mut()
        .set_ghosts(&[(wire_id, [0.92, 0.96, 1.0, 0.68])]);
    frame.set_entity_displays([(wire_id, handle, &display)]);

    let lamp = LightSettings::at_eye();
    let px_at = |buf: &[u8], col: u32, row: u32| -> [u8; 4] {
        let i = ((row * w + col) * 4) as usize;
        [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
    };

    // Near distance (`t = 10` to front face x = 20): camera looks into corner 0 (`[20..52,
    // 30..62, 30..62]`). With forward +X and up +Z, screen-right is -Y, so the front vertical
    // outer corner arm at `y = 30.0` projects to col ~93 (1-voxel arm interior `y = 30.5` at
    // col ~88) and the front horizontal outer corner arm at `z = 30.0` projects to row ~93
    // (arm interior `z = 30.5` at row ~88).
    let near_cam = Camera {
        position: Vec3::new(10.0, 32.5, 32.5),
        yaw: 0.0,
        pitch: 0.0,
        vfov: 1.0,
    };
    frame.render(&gpu, &near_cam, &lamp);
    let near_img = svet_render::debug::read_rgba8(&device, &queue, frame.target());
    let mid_row = h / 2;
    let mid_col = w / 2;
    let center = px_at(&near_img, mid_col, mid_row);
    assert_rgb(
        center,
        [0.5, 0.5, 0.5],
        "8-corner box interior shows grey wall",
    );

    let right_edge_hits: Vec<u32> = (84..100)
        .filter(|&col| {
            let p = px_at(&near_img, col, mid_row);
            p[0] > center[0] + 25 && p[2] > center[2] + 25 && p[0] < 248
        })
        .collect();
    assert!(
        !right_edge_hits.is_empty() && right_edge_hits.len() <= 3,
        "8-corner vertical outer edge should be a crisp 1..=3 px translucent hairline (hits at cols {right_edge_hits:?})"
    );
    // Interior of the 1-voxel corner arm (`y = 30.5`, col ~88) must pass cleanly through to the
    // grey wall behind it (if `WIRE_CORNER_MAX` were too small, solid DDA would hit here).
    let arm_interior = px_at(&near_img, 88, mid_row);
    assert_rgb(
        arm_interior,
        [0.5, 0.5, 0.5],
        "interior of 1-voxel vertical corner arm passes through to grey wall",
    );

    let bottom_edge_hits: Vec<u32> = (84..100)
        .filter(|&row| {
            let p = px_at(&near_img, mid_col, row);
            p[0] > center[0] + 25 && p[2] > center[2] + 25 && p[0] < 248
        })
        .collect();
    assert!(
        !bottom_edge_hits.is_empty() && bottom_edge_hits.len() <= 3,
        "8-corner horizontal outer edge should be a crisp 1..=3 px translucent hairline (hits at rows {bottom_edge_hits:?})"
    );
    let bottom_arm_interior = px_at(&near_img, mid_col, 88);
    assert_rgb(
        bottom_arm_interior,
        [0.5, 0.5, 0.5],
        "interior of 1-voxel horizontal corner arm passes through to grey wall",
    );

    // Medium distance (`t = 30`): outer corner edge (`y = 30.0`, col ~74) remains a crisp
    // 1..=3 px hairline.
    let mid_cam = Camera {
        position: Vec3::new(-10.0, 32.5, 32.5),
        yaw: 0.0,
        pitch: 0.0,
        vfov: 1.0,
    };
    frame.render(&gpu, &mid_cam, &lamp);
    let mid_img = svet_render::debug::read_rgba8(&device, &queue, frame.target());
    let mid_center = px_at(&mid_img, mid_col, mid_row);
    assert_rgb(
        mid_center,
        [0.5, 0.5, 0.5],
        "8-corner mid-range center shows grey wall",
    );
    let mid_right_hits: Vec<u32> = (68..78)
        .filter(|&col| {
            let p = px_at(&mid_img, col, mid_row);
            p[0] > mid_center[0] + 25 && p[2] > mid_center[2] + 25 && p[0] < 248
        })
        .collect();
    assert!(
        !mid_right_hits.is_empty() && mid_right_hits.len() <= 3,
        "8-corner mid-range vertical edge should remain a crisp 1..=3 px hairline (hits at cols {mid_right_hits:?})"
    );
}
