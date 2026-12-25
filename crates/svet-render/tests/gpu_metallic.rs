//! Opaque metallic and GGX specular shading tests (ADR-0128, Plan 0173).

mod support;

use std::f32::consts::FRAC_PI_4;
use std::sync::Arc;

use support::device;
use svet_entity::{EntitySet, Model, Part, Pose, Quat};
use svet_render::debug::{
    compute_pipelines_created, direct, irradiance, pipeline_build_times, read_rgba8, read_rgba16f,
};
use svet_render::test_support::{FrameOnce, FrameSetters};
use svet_render::{
    BakeSettings, Camera, Frame, GpuWorld, Light, LightSettings, Profile, RenderSettings,
    exposure::Exposure,
    glam::Vec3,
    settings::{Lighting, LookSettings, ToneMap, UpscalerChoice, ViewMode},
    wgpu,
};
use svet_world::*;

fn sync_world(device: &wgpu::Device, queue: &wgpu::Queue, world: &World) -> GpuWorld {
    let mut gpu = GpuWorld::new(device, queue, world.extent());
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    gpu.sync(world, &mut enc).expect("sync");
    queue.submit([enc.finish()]);
    gpu
}

fn linear_frame(device: &wgpu::Device, queue: &wgpu::Queue, w: u32, h: u32) -> Frame {
    let mut frame = Frame::new(device, queue, w, h);
    frame.set_lighting(Lighting {
        lamp: false,
        filter: false,
        lamp_bounce: false,
        light_floor: 0.0,
        tone_map: ToneMap::Identity,
        exposure: Exposure::Manual(1.0),
        ..Lighting::default()
    });
    frame.set_look(LookSettings {
        view: ViewMode::Shaded,
        ..LookSettings::default()
    });
    frame
}

fn srgb_to_linear_u8(v: u8) -> f32 {
    (f32::from(v) / 255.0).powf(2.2)
}

fn linear_lum(px: [u8; 4]) -> f32 {
    0.2126 * srgb_to_linear_u8(px[0])
        + 0.7152 * srgb_to_linear_u8(px[1])
        + 0.0722 * srgb_to_linear_u8(px[2])
}

/// Plan 0173 Phase 1:
/// 1. A matte `roughness = 1.0, metallic = 0.0` wall matches analytic Lambertian diffuse
///    baseline within `1/255`.
/// 2. A `metallic = 1.0, roughness = 0.2` gold floor produces a tinted highlight (`R > G > B`,
///    `> 3x` off-axis luminance) at the mirror angle to an unshadowed spot light.
/// 3. Placing an occluder between the spot light and gold surface drops that highlight to `0`.
#[test]
fn matte_invariance_gold_ggx_highlight_and_occlusion() {
    let Some((device, queue)) = device() else {
        return;
    };
    let mut table = MaterialTable::new();
    let matte_albedo = [0.60_f32, 0.45, 0.30];
    let matte = table.push(Material {
        albedo: matte_albedo,
        roughness: 1.0,
        metallic: 0.0,
        ..Material::named("matte_wall")
    });
    let gold = table.push(Material {
        albedo: [0.95, 0.72, 0.22],
        roughness: 0.2,
        metallic: 1.0,
        ..Material::named("gold")
    });
    let blocker = table.push(Material {
        albedo: [0.2; 3],
        roughness: 1.0,
        metallic: 0.0,
        ..Material::named("blocker")
    });

    // Two adjacent flat slabs at z < 8: y < 32 matte wall, y >= 32 gold block.
    let extent = ChunkExtent::new([0, 0, 0], [1, 1, 1]);
    let world = World::generate(
        extent,
        &FnSource(move |[_, y, z]: [i32; 3]| {
            if z < 8 {
                if y < 32 { matte } else { gold }
            } else {
                AIR
            }
        }),
        &table,
    );
    let mut gpu = sync_world(&device, &queue, &world);
    let (w, h) = (33u32, 33u32);
    let mut frame = linear_frame(&device, &queue, w, h);
    let center = ((h / 2) * w + (w / 2)) as usize * 4;

    // 1. Matte wall at (32.0, 16.0, 8.0) lit by a point light at (32.0, 16.0, 16.0):
    //    dist = 8.0, ndl = 1.0, intensity = 32.0 -> lit = 0.5 -> linear = matte_albedo * 0.5.
    let matte_cam = Camera {
        position: Vec3::new(24.0, 16.0, 16.0),
        yaw: 0.0,
        pitch: -FRAC_PI_4,
        vfov: 0.8,
    };
    let matte_light = Light::point([32.0, 16.0, 16.0], 32.0);
    frame.set_lights(&[matte_light]);
    frame.render(&gpu, &matte_cam, &LightSettings::at_eye());
    let matte_img = read_rgba8(&device, &queue, frame.target());
    let matte_px = &matte_img[center..center + 4];
    for c in 0..3 {
        let want = (matte_albedo[c] * 0.5).clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0;
        let diff = (f32::from(matte_px[c]) - want).abs();
        assert!(
            diff <= 1.0,
            "matte wall ch {c}: got {}, want {want:.2} (diff {diff:.2} > 1/255)",
            matte_px[c]
        );
    }

    // 2. Gold surface at (32.0, 48.0, 8.0) viewed at 45 deg from (24.0, 48.0, 16.0):
    //    mirror direction is (+1, 0, +1)/sqrt(2), so spot light at (40.0, 48.0, 16.0) aims
    //    directly at the hit along the mirror angle (`vpx > 2.5`, crisp GGX lobe).
    let gold_cam = Camera {
        position: Vec3::new(24.0, 48.0, 16.0),
        yaw: 0.0,
        pitch: -FRAC_PI_4,
        vfov: 0.8,
    };
    let hit_pt = Vec3::new(32.0, 48.0, 8.0);
    let mirror_pos = Vec3::new(40.0, 48.0, 16.0);
    let mirror_spot = Light {
        pos: mirror_pos.to_array(),
        dir: (hit_pt - mirror_pos).normalize().to_array(),
        intensity: 0.4,
        color: [1.0; 3],
        cos_inner: 0.90,
        cos_outer: 0.75,
        flags: Light::ON | Light::SHADOWS,
        _pad: [0; 3],
    };
    frame.set_lights(&[mirror_spot]);
    frame.render(&gpu, &gold_cam, &LightSettings::at_eye());
    let mirror_img = read_rgba8(&device, &queue, frame.target());
    let mpx = [
        mirror_img[center],
        mirror_img[center + 1],
        mirror_img[center + 2],
        mirror_img[center + 3],
    ];
    assert!(
        mpx[0] > mpx[1] && mpx[1] > mpx[2] && mpx[0] > 120,
        "gold mirror highlight must be tinted R > G > B and bright, got {mpx:?}"
    );

    // Off-axis spot light at the exact same distance (8*sqrt(2)) and elevation (ndl = cos 45),
    // rotated 90 deg in azimuth so the half-vector tilts well away from +Z.
    let off_pos = Vec3::new(32.0, 40.0, 16.0);
    let off_spot = Light {
        pos: off_pos.to_array(),
        dir: (hit_pt - off_pos).normalize().to_array(),
        ..mirror_spot
    };
    frame.set_lights(&[off_spot]);
    frame.render(&gpu, &gold_cam, &LightSettings::at_eye());
    let off_img = read_rgba8(&device, &queue, frame.target());
    let opx = [
        off_img[center],
        off_img[center + 1],
        off_img[center + 2],
        off_img[center + 3],
    ];
    let mirror_lum = linear_lum(mpx);
    let off_lum = linear_lum(opx);
    assert!(
        mirror_lum > 3.0 * off_lum.max(1e-4),
        "gold mirror highlight lum ({mirror_lum:.4}, {mpx:?}) must exceed 3x off-axis ({off_lum:.4}, {opx:?})"
    );

    // 3. Place an occluder between the hit (32, 48, 8) and the mirror spot (40, 48, 16),
    //    restore the mirror spot light, and verify the highlight drops to 0.
    let (mut writer, _residency) = world.into_writer();
    writer
        .apply(&EditOp::box_(
            Fixed3([35 * FIXED_ONE, 45 * FIXED_ONE, 11 * FIXED_ONE]),
            Fixed3([38 * FIXED_ONE, 51 * FIXED_ONE, 14 * FIXED_ONE]),
            Mode::Fill(blocker),
        ))
        .expect("place occluder");
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    gpu.sync(writer.world(), &mut enc).expect("sync occluder");
    queue.submit([enc.finish()]);

    frame.set_lights(&[mirror_spot]);
    frame.render(&gpu, &gold_cam, &LightSettings::at_eye());
    let occ_img = read_rgba8(&device, &queue, frame.target());
    let occ_px = &occ_img[center..center + 3];
    assert_eq!(
        occ_px,
        &[0, 0, 0],
        "occluded gold highlight must drop to 0, got {occ_px:?}"
    );
}

/// Closed 1-chunk room (air in `x: 4..60, y: 4..60, z: 8..32`), gold floor (`z == 7`,
/// `y: 16..48`), polished stone strip (`z == 7`, `y: 48..56`), and warm ore emitter high on the
/// `-X` wall. Returns `(world, cyan_id, white_id)` so the cyan emitter column and indoor white
/// entity pillar can be placed after the Floor ore-only check.
fn closed_room_world() -> (World, MaterialId, MaterialId) {
    let mut table = MaterialTable::new();
    let rock = table.push(Material {
        albedo: [0.18, 0.18, 0.20],
        roughness: 1.0,
        metallic: 0.0,
        ..Material::named("rock")
    });
    let ore = table.push(Material {
        albedo: [0.80, 0.50, 0.20],
        emission: [3.5, 1.8, 0.6],
        roughness: 1.0,
        metallic: 0.0,
        ..Material::named("ore")
    });
    let gold = table.push(Material {
        albedo: [0.95, 0.72, 0.22],
        roughness: 0.25,
        metallic: 1.0,
        ..Material::named("gold")
    });
    let cyan = table.push(Material {
        albedo: [0.05, 0.85, 1.0],
        emission: [0.1, 3.5, 5.0],
        roughness: 1.0,
        metallic: 0.0,
        ..Material::named("cyan_col")
    });
    let polished = table.push(Material {
        albedo: [0.28, 0.28, 0.30],
        roughness: 0.20,
        metallic: 0.0,
        ..Material::named("polished_stone")
    });
    let white = table.push(Material {
        albedo: [0.95, 0.95, 0.95],
        roughness: 1.0,
        metallic: 0.0,
        ..Material::named("white_entity")
    });
    let world = World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &FnSource(move |[x, y, z]: [i32; 3]| {
            let in_room = (4..60).contains(&x) && (4..60).contains(&y) && (8..32).contains(&z);
            if !in_room {
                if z == 7 && (16..48).contains(&x) && (16..48).contains(&y) {
                    return gold;
                }
                if z == 7 && (16..48).contains(&x) && (48..56).contains(&y) {
                    return polished;
                }
                return rock;
            }
            if (4..6).contains(&x) && (20..44).contains(&y) && (20..26).contains(&z) {
                return ore;
            }
            AIR
        }),
        &table,
    );
    (world, cyan, white)
}

/// Places a non-emissive matte white entity pillar on the `-Y` mirror half lit solely by
/// indoor `bake::Store` (zero sky, zero list lights, zero emission) and verifies `Rich`
/// reflects it as non-black warm radiance brighter than the dark 0.18 rock back wall while
/// creating only lazy `hit (entities)` (`P_LIGHT_RICH` was already pre-warmed).
fn assert_indoor_entity_reflection(
    dev: (&wgpu::Device, &wgpu::Queue),
    frame: &mut Frame,
    gpu: &GpuWorld,
    world: &World,
    cam: &Camera,
    white: MaterialId,
    dark_half: [u8; 4],
) {
    let (device, queue) = dev;
    let w = frame.target().width();
    let pillar = Part {
        volume: Arc::new(Prefab::new([6, 16, 20], vec![white; 6 * 16 * 20], None)),
        parent: None,
        pivot: [0, 0, 0],
        detail: 1,
        coarse: 1,
    };
    let model = Arc::new(Model::new(vec![pillar]).expect("one part"));
    let handle = frame
        .entity_mirror_mut()
        .upload_model(&model, &world.materials())
        .expect("upload entity pillar");
    let mut set = EntitySet::new();
    let mut pose = Pose::rest(&model);
    pose.root = Fixed3([40 * FIXED_ONE, 14 * FIXED_ONE, 8 * FIXED_ONE]);
    pose.root_q = Quat::IDENTITY;
    let eid = set.insert(model, pose).expect("pose fits");
    frame.set_entities(&set, &[(eid, handle)]);

    let before_rich_ent = compute_pipelines_created();
    frame.render(gpu, cam, &LightSettings::at_eye());
    assert_eq!(
        compute_pipelines_created(),
        before_rich_ent,
        "Rich entity frame after prepare_entities must build 0 pipelines"
    );
    let ent_img = read_rgba8(device, queue, frame.target());
    let i = (11 * w + 12) as usize * 4;
    let ent_refl = [ent_img[i], ent_img[i + 1], ent_img[i + 2], ent_img[i + 3]];
    assert!(
        ent_refl[0] > 20 && ent_refl[0] > dark_half[0].saturating_add(8),
        "Rich reflected indoor entity lit by bake::Store must be non-black and brighter than rock wall: ent={ent_refl:?} vs rock={dark_half:?}"
    );
}

/// Plan 0173 Phase 2:
/// 1. A `metallic = 1.0, roughness = 0.25` gold block in a closed room lit solely by baked
///    emissive ore reads `> 12/255` tinted radiance on `Floor` with `0` extra rays in
///    `VIEW_STEPS`.
/// 2. Under `Profile::Rich`, the gold block reflects an adjacent cyan emitter column in its
///    mirror half (and a grazing `metallic = 0.0, roughness = 0.20` polished stone strip also
///    catches the reflection) while keeping `0` frame-to-frame pixel drift at a still camera
///    with `FSR 2` off.
#[test]
fn baked_indoor_reflection_and_rich_glossy_march() {
    let Some((device, queue)) = device() else {
        return;
    };
    let (world, cyan, white) = closed_room_world();
    let mut gpu = sync_world(&device, &queue, &world);
    let (w, h) = (16u32, 16u32);
    let mut frame = Frame::with_threads(
        &device,
        &queue,
        [w, h],
        [w, h],
        svet_render::ThreadPlan {
            pipelines: 4,
            ..svet_render::ThreadPlan::here(None)
        },
    );

    let mut floor_settings = RenderSettings::profile(Profile::Floor);
    floor_settings.upscaler = UpscalerChoice::Off;
    floor_settings.lighting = Lighting {
        lamp: false,
        filter: false,
        lamp_bounce: false,
        light_floor: 0.0,
        tone_map: ToneMap::Identity,
        exposure: Exposure::Manual(1.0),
        ..Lighting::default()
    };
    frame.apply_settings(&floor_settings);
    frame.set_lights(&[]);
    frame.set_sky(None);

    // Lockstep bake of the closed room lit solely by warm emissive ore.
    let bake_cfg = BakeSettings {
        brick_samples: 4,
        ..BakeSettings::default()
    };
    frame
        .light_mut()
        .bake_until(&mut gpu, &world, world.extent(), &bake_cfg, &mut |_| {})
        .expect("bake closed room");

    // Camera at (20, 32, 16) looking +X and down at the gold floor around x=31, y=32, z=8:
    // +Y is left (px.x < w/2); -Y is right (px.x > w/2).
    let cam = Camera {
        position: Vec3::new(20.0, 32.0, 16.0),
        yaw: 0.0,
        pitch: -0.58,
        vfov: 0.9,
    };
    frame.render(&gpu, &cam, &LightSettings::at_eye());
    let floor_img = read_rgba8(&device, &queue, frame.target());
    let px_at = |img: &[u8], x: u32, y: u32| -> [u8; 4] {
        let i = (y * w + x) as usize * 4;
        [img[i], img[i + 1], img[i + 2], img[i + 3]]
    };

    // 1a. On Floor, the gold floor (lit solely by baked emissive ore) reads > 12/255 tinted
    //     gold radiance (R > G > B).
    let floor_gold = px_at(&floor_img, 8, 11);
    assert!(
        floor_gold[0] > 12 && floor_gold[0] > floor_gold[1] && floor_gold[1] > floor_gold[2],
        "Floor baked indoor gold must read > 12/255 tinted radiance (R > G > B), got {floor_gold:?}"
    );

    // 1b. VIEW_STEPS on Floor records 0 shadow/reflection rays when lights and sky are off.
    let mut steps_look = floor_settings.look;
    steps_look.view = ViewMode::Steps;
    frame.set_look(steps_look);
    frame.render(&gpu, &cam, &LightSettings::at_eye());
    let irr_steps = read_rgba16f(&device, &queue, irradiance(&frame));
    let dir_steps = read_rgba16f(&device, &queue, direct(&frame));
    let total_rays: f32 = irr_steps.iter().chain(dir_steps.iter()).map(|v| v[3]).sum();
    assert_eq!(
        total_rays, 0.0,
        "Floor must cast 0 extra rays in VIEW_STEPS, got {total_rays}"
    );
    steps_look.view = ViewMode::Shaded;
    frame.set_look(steps_look);

    // 2. Place an adjacent cyan emitter column on ONLY the +Y mirror half (x: 42..46,
    //    y: 34..56, z: 8..32), sync to GPU, and verify Profile::Rich reflects it in the mirror
    //    half while keeping 0 frame-to-frame pixel drift at a still camera (FSR 2 off).
    let (mut writer, _residency) = world.into_writer();
    writer
        .apply(&EditOp::box_(
            Fixed3([42 * FIXED_ONE, 34 * FIXED_ONE, 8 * FIXED_ONE]),
            Fixed3([46 * FIXED_ONE, 56 * FIXED_ONE, 31 * FIXED_ONE]),
            Mode::Fill(cyan),
        ))
        .expect("place cyan column");
    let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    gpu.sync(writer.world(), &mut enc).expect("sync cyan");
    queue.submit([enc.finish()]);

    let mut rich_settings = RenderSettings::profile(Profile::Rich);
    rich_settings.upscaler = UpscalerChoice::Off;
    rich_settings.lighting = floor_settings.lighting;
    frame.apply_settings(&rich_settings);

    // Pre-warming via `prepare_entities` under `WaterReflection::FullTrace` (`Profile::Rich`)
    // compiles `P_LIGHT_RICH` and `P_LIGHT_RICH_BARE` in parallel with entity pipelines ahead
    // of Frame 0 so rendering under `Profile::Rich` creates 0 pipelines synchronously on the
    // UI thread (Plan 0173 Phase 5).
    frame.prepare_entities();
    let built_labels: Vec<&str> = pipeline_build_times(&frame)
        .into_iter()
        .map(|(label, _)| label)
        .collect();
    assert!(
        built_labels.contains(&"light (rich)")
            && built_labels.contains(&"light (rich, no entities)"),
        "prepare_entities under Profile::Rich must pre-warm both rich light variants, got {built_labels:?}"
    );
    let before_rich_bare = compute_pipelines_created();
    frame.render(&gpu, &cam, &LightSettings::at_eye());
    assert_eq!(
        compute_pipelines_created(),
        before_rich_bare,
        "Rich bare frame after prepare_light_rich must build 0 pipelines"
    );
    let rich_a = read_rgba8(&device, &queue, frame.target());
    frame.render(&gpu, &cam, &LightSettings::at_eye());
    let rich_b = read_rgba8(&device, &queue, frame.target());
    assert_eq!(
        rich_a, rich_b,
        "Rich glossy reflection must have 0 frame-to-frame pixel drift at a still camera"
    );

    let mirror_half = px_at(&rich_a, 4, 11);
    let dark_half = px_at(&rich_a, 12, 11);
    assert!(
        mirror_half[1] > dark_half[1].saturating_add(40)
            && mirror_half[2] > dark_half[2].saturating_add(20),
        "Rich gold mirror half must reflect cyan emitter column: mirror={mirror_half:?} vs dark={dark_half:?}"
    );

    // 3. Smooth non-metal polished stone (`metallic == 0.0, roughness == 0.20`) at grazing view
    //    angle (`ndv ~ 0.19`, `F_view > 0.25`) reflects the cyan emitter column on Rich,
    //    brighter than on Floor (Plan 0173 Notes).
    let graze_cam = Camera {
        position: Vec3::new(16.0, 52.0, 10.5),
        yaw: 0.0,
        pitch: -0.19,
        vfov: 0.7,
    };
    frame.apply_settings(&floor_settings);
    frame.render(&gpu, &graze_cam, &LightSettings::at_eye());
    let stone_floor = px_at(&read_rgba8(&device, &queue, frame.target()), 8, 11);

    frame.apply_settings(&rich_settings);
    frame.render(&gpu, &graze_cam, &LightSettings::at_eye());
    let stone_rich = px_at(&read_rgba8(&device, &queue, frame.target()), 8, 11);
    assert!(
        stone_rich[2] > stone_floor[2].saturating_add(20)
            && stone_rich[1] > stone_floor[1].saturating_add(20),
        "Rich grazing polished stone must reflect cyan column: rich={stone_rich:?} vs floor={stone_floor:?}"
    );

    assert_indoor_entity_reflection(
        (&device, &queue),
        &mut frame,
        &gpu,
        writer.world(),
        &cam,
        white,
        dark_half,
    );
}
