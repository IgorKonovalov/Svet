//! `Frame::reload_shaders` on the software adapter: a clean override of `composite.wgsl` is
//! swapped in, a broken one is an error that leaves the old pipelines drawing, and the built-in
//! text swaps back. The world is a cavity carved in solid rock (`test_support::WorldRig`).

use svet_render::exposure::ExposureState;
use svet_render::test_support::{FrameSetters, WorldRig, camera_looking_x};
use svet_render::{
    Camera, Frame, GpuWorld, GpuWorldConfig, LightSettings, MirrorWindow, ModuleOverrides,
    SHADER_MODULES, settings::UpscalerKind,
};
use svet_world::{
    ChunkExtent, EditOp, FIXED_ONE, Material, MaterialTable, Mode, UniformSource, VoxelCoord,
    World, center_of_voxel,
};

const SIZE: [u32; 2] = [64, 48];

/// `composite_px`'s last store, the shaded view's.
const LAST_STORE: &str = "    textureStore(target_tex, px, vec4<f32>(c, 1.0));\n    return meter;";

/// Solid material 1 over chunks `[-1, 1)^3`, carved by a radius-24 sphere at voxel
/// `[0, 0, 0]`.
fn cavity() -> std::sync::Arc<World> {
    let mut table = MaterialTable::new();
    let mut m = Material::named("rock");
    m.albedo = [0.42, 0.38, 0.34];
    assert_eq!(table.push(m), 1);
    let (mut writer, _residency) = World::generate(
        ChunkExtent::new([-1, -1, -1], [1, 1, 1]),
        &UniformSource(1),
        &table,
    )
    .into_writer();
    let world = std::sync::Arc::clone(writer.world());
    writer
        .apply(&EditOp::sphere(
            center_of_voxel([0, 0, 0]),
            24 * FIXED_ONE,
            Mode::Carve,
        ))
        .expect("the cavity is resident");
    world
}

fn module_src(name: &str) -> &'static str {
    SHADER_MODULES
        .iter()
        .find(|(n, _)| *n == name)
        .unwrap_or_else(|| panic!("{name} is listed"))
        .1
}

fn with_module(name: &str, text: String) -> ModuleOverrides {
    ModuleOverrides::from([(name.to_string(), text)])
}

fn composite() -> &'static str {
    module_src("composite.wgsl")
}

fn with_composite(text: String) -> ModuleOverrides {
    with_module("composite.wgsl", text)
}

/// The 1-based line of `text` holding `needle`.
fn line_of(text: &str, needle: &str) -> usize {
    text.lines()
        .position(|l| l.contains(needle))
        .expect("the needle is in the text")
        + 1
}

/// On the cavity at 64 x 48, after 16 frames: an override of `composite.wgsl` whose last store
/// writes magenta returns `Ok` naming the pass that joins it (`composite`)
/// and the next frame's image is magenta at every pixel; an override missing a semicolon
/// returns `Err` whose message leads with `composite.wgsl:<the brace's line>: expected ;` and the next
/// frame is byte-identical to the one before; the clean override again changes nothing
/// (`Ok`, no pass); the built-in text swaps back (`Ok`, the same two passes) and the image is
/// not magenta. With FSR 2 on, the composite's FSR 2 variant joins the reload.
#[test]
fn a_reload_swaps_a_clean_compile_and_keeps_the_old_on_an_error() {
    let Some(mut rig) = WorldRig::new(cavity(), SIZE, SIZE, camera_looking_x([0.5, 0.5, 0.5]))
    else {
        return;
    };
    let light = LightSettings::default();
    for _ in 0..16 {
        rig.step(&light);
    }
    let pixels = (SIZE[0] * SIZE[1]) as usize;
    let before = rig.frame.read_rgba8();
    assert_ne!(
        before
            .chunks(4)
            .filter(|p| *p == [255, 0, 255, 255])
            .count(),
        pixels,
        "the scene is not magenta before the reload"
    );

    let builtin = composite();
    assert_eq!(builtin.matches(LAST_STORE).count(), 1);
    let magenta = builtin.replace(
        LAST_STORE,
        "    textureStore(target_tex, px, vec4<f32>(1.0, 0.0, 1.0, 1.0));\n    return meter;",
    );
    let ok = rig
        .frame
        .reload_shaders(&with_composite(magenta.clone()))
        .expect("the magenta override compiles");
    println!("magenta: {:?} in {:.1} ms", ok.passes, ok.ms);
    assert_eq!(ok.passes, ["composite"]);
    rig.step(&light);
    let tinted = rig.frame.read_rgba8();
    let magenta_px = tinted
        .chunks(4)
        .filter(|p| *p == [255, 0, 255, 255])
        .count();
    assert_eq!(magenta_px, pixels, "every pixel magenta");

    let broken = magenta.replacen("    return meter;", "    return meter", 1);
    let broken_line = line_of(&magenta, "    return meter;");
    let err = rig
        .frame
        .reload_shaders(&with_composite(broken))
        .expect_err("a missing semicolon does not compile");
    println!("broken: {err}");
    // naga meets the missing `;` at the closing brace, the line after the break.
    let lead = format!("composite.wgsl:{}: expected `;`", broken_line + 1);
    assert!(
        err.message.starts_with(&lead),
        "the message leads with {lead}: {}",
        err.message
    );
    assert_eq!(err.modules, ["composite.wgsl"]);
    rig.step(&light);
    assert_eq!(
        rig.frame.read_rgba8(),
        tinted,
        "the old pipelines keep drawing"
    );

    let same = rig
        .frame
        .reload_shaders(&with_composite(magenta.clone()))
        .expect("the magenta override still compiles");
    assert!(same.passes.is_empty(), "nothing changed: {:?}", same.passes);

    let back = rig
        .frame
        .reload_shaders(&with_composite(builtin.to_string()))
        .expect("the built-in text compiles");
    assert_eq!(back.passes, ["composite"]);
    rig.step(&light);
    let restored = rig.frame.read_rgba8();
    assert_ne!(
        restored
            .chunks(4)
            .filter(|p| *p == [255, 0, 255, 255])
            .count(),
        pixels,
        "the scene is back"
    );

    rig.frame.set_upscaler_kind(UpscalerKind::Fsr2(
        svet_render::settings::Fsr2Settings::default(),
    ));
    rig.step(&light);
    let fsr = rig
        .frame
        .reload_shaders(&with_composite(magenta))
        .expect("the magenta override compiles with FSR 2 on");
    assert_eq!(fsr.passes, ["composite", "composite hdr"]);
}

/// Hot-reloading FSR 2 modules (`fsr2/tone.wgsl` on the Ours path and `fsr2/motion.wgsl` on the
/// AMD path) swaps in clean overrides, reports located errors while keeping old pipelines drawing,
/// and restores built-in output.
#[test]
fn fsr2_reloads_and_keeps_old_on_error() {
    let Some(mut rig) = WorldRig::new(cavity(), SIZE, SIZE, camera_looking_x([0.5, 0.5, 0.5]))
    else {
        return;
    };
    rig.frame
        .set_upscaler_kind(UpscalerKind::Fsr2(svet_render::settings::Fsr2Settings {
            sharpness: 0.0,
            ..Default::default()
        }));
    let light = LightSettings::default();
    for _ in 0..4 {
        rig.step(&light);
    }
    let pixels = (SIZE[0] * SIZE[1]) as usize;
    let before = rig.frame.read_rgba8();
    assert_ne!(
        before
            .chunks(4)
            .filter(|p| *p == [255, 0, 255, 255])
            .count(),
        pixels,
        "scene is not magenta before FSR 2 reload"
    );

    let tone_builtin = module_src("fsr2/tone.wgsl");
    let store = "textureStore(tone_out, px, vec4<f32>(out, 1.0));";
    assert_eq!(tone_builtin.matches(store).count(), 1);
    let magenta = tone_builtin.replace(
        store,
        "textureStore(tone_out, px, vec4<f32>(1.0, 0.0, 1.0, 1.0));",
    );
    let ok = rig
        .frame
        .reload_shaders(&with_module("fsr2/tone.wgsl", magenta.clone()))
        .expect("fsr2/tone.wgsl override compiles");
    assert_eq!(ok.passes, ["fsr2 tone"]);
    rig.step(&light);
    let tinted = rig.frame.read_rgba8();
    assert_eq!(
        tinted
            .chunks(4)
            .filter(|p| *p == [255, 0, 255, 255])
            .count(),
        pixels,
        "reloaded fsr2 tone writes magenta"
    );

    let broken = magenta.replacen(
        "textureStore(tone_out, px, vec4<f32>(1.0, 0.0, 1.0, 1.0));",
        "textureStore(tone_out, px, vec4<f32>(1.0, 0.0, 1.0, 1.0))",
        1,
    );
    let err = rig
        .frame
        .reload_shaders(&with_module("fsr2/tone.wgsl", broken))
        .expect_err("broken fsr2/tone.wgsl must fail");
    assert!(
        err.message.starts_with("fsr2/tone.wgsl:"),
        "error locates fsr2/tone.wgsl: {}",
        err.message
    );
    assert_eq!(err.modules, ["fsr2/tone.wgsl"]);
    rig.step(&light);
    assert_eq!(
        rig.frame.read_rgba8(),
        tinted,
        "old fsr2 tone pipeline keeps drawing after error"
    );

    // AMD side: editing `fsr2/motion.wgsl` reloads both reconstruct and depth clip, and a syntax
    // error locates inside `fsr2/motion.wgsl`.
    let motion_builtin = module_src("fsr2/motion.wgsl");
    let motion_ok = format!("// reload-probe\n{motion_builtin}");
    let ok = rig
        .frame
        .reload_shaders(&ModuleOverrides::from([
            ("fsr2/tone.wgsl".to_string(), magenta),
            ("fsr2/motion.wgsl".to_string(), motion_ok),
        ]))
        .expect("fsr2/motion.wgsl override compiles");
    assert_eq!(
        ok.passes,
        ["fsr2 reconstruct previous depth", "fsr2 depth clip"]
    );
    let err = rig
        .frame
        .reload_shaders(&with_module(
            "fsr2/motion.wgsl",
            format!("{motion_builtin}\nfn broken_motion( {{"),
        ))
        .expect_err("broken fsr2/motion.wgsl must fail");
    assert!(
        err.message.starts_with("fsr2/motion.wgsl:"),
        "error locates fsr2/motion.wgsl: {}",
        err.message
    );

    let back = rig
        .frame
        .reload_shaders(&ModuleOverrides::new())
        .expect("restoring built-in FSR 2 shaders compiles");
    assert_eq!(
        back.passes,
        [
            "fsr2 tone",
            "fsr2 reconstruct previous depth",
            "fsr2 depth clip"
        ]
    );
    rig.step(&light);
    let restored = rig.frame.read_rgba8();
    assert_ne!(
        restored
            .chunks(4)
            .filter(|p| *p == [255, 0, 255, 255])
            .count(),
        pixels,
        "built-in fsr2 tone restored"
    );
}

/// Hot-reloading `exposure.wgsl` updates `ExposureState`, rejects broken overrides while preserving
/// the old pipeline, and restores cleanly.
#[test]
fn exposure_reloads_and_keeps_old_on_error() {
    let Some(mut rig) = WorldRig::new(cavity(), SIZE, SIZE, camera_looking_x([0.5, 0.5, 0.5]))
    else {
        return;
    };
    let light = LightSettings::default();
    for _ in 0..4 {
        rig.step(&light);
    }
    let read_exposure = |rig: &WorldRig| {
        ExposureState::from_bytes(&svet_render::debug::read_buffer(
            &rig.device,
            &rig.queue,
            svet_render::debug::exposure_state(&rig.frame),
            0,
            28,
        ))
    };
    let before = read_exposure(&rig);
    assert_eq!(before.current, 1.0);

    let builtin = module_src("exposure.wgsl");
    let assign = "s.current = ex.manual;";
    assert_eq!(builtin.matches(assign).count(), 1);
    let boosted = builtin.replace(assign, "s.current = 4.0;");
    let ok = rig
        .frame
        .reload_shaders(&with_module("exposure.wgsl", boosted.clone()))
        .expect("exposure override compiles");
    assert_eq!(ok.passes, ["exposure"]);
    rig.step(&light);
    let after = read_exposure(&rig);
    assert_eq!(after.current, 4.0, "reloaded exposure writes 4.0");

    let broken = boosted.replacen("s.current = 4.0;", "s.current = 4.0", 1);
    let err = rig
        .frame
        .reload_shaders(&with_module("exposure.wgsl", broken))
        .expect_err("broken exposure.wgsl must fail");
    assert!(
        err.message.starts_with("exposure.wgsl:"),
        "error locates exposure.wgsl: {}",
        err.message
    );
    assert_eq!(err.modules, ["exposure.wgsl"]);
    rig.step(&light);
    assert_eq!(
        read_exposure(&rig).current,
        4.0,
        "old exposure pipeline keeps running after error"
    );

    let back = rig
        .frame
        .reload_shaders(&ModuleOverrides::new())
        .expect("restoring exposure.wgsl compiles");
    assert_eq!(back.passes, ["exposure"]);
    rig.step(&light);
    assert_eq!(
        read_exposure(&rig).current,
        1.0,
        "built-in exposure restored"
    );
}

/// Hot-reloading `sky_view.wgsl` and `sky_transmittance.wgsl` rebuilds the sky LUT pipelines,
/// updates sky output visibly, preserves the old pipeline on error, and restores cleanly.
#[test]
fn sky_reloads_and_keeps_old_on_error() {
    let table = MaterialTable::new();
    let world = std::sync::Arc::new(World::generate(
        ChunkExtent::new([0, 0, 0], [1, 1, 1]),
        &UniformSource(0),
        &table,
    ));
    let Some(mut rig) = WorldRig::new(world, SIZE, SIZE, camera_looking_x([0.5, 0.5, 24.5])) else {
        return;
    };
    let sun = svet_render::sky::Body::sun([0.4, 0.3, 0.86]);
    let moon = svet_render::sky::Body::moon([-0.4, -0.3, -0.86]);
    rig.frame
        .set_sky(Some(svet_render::sky::Sky::new(sun, moon)));
    let light = LightSettings::default();
    for _ in 0..3 {
        rig.step(&light);
    }
    let center = |rgba: &[u8]| {
        let i = ((SIZE[1] / 2) * SIZE[0] + (SIZE[0] / 2)) as usize * 4;
        [rgba[i], rgba[i + 1], rgba[i + 2], rgba[i + 3]]
    };
    let before = center(&rig.frame.read_rgba8());
    assert!(
        before[2] >= before[1],
        "day sky before reload is not forced pure green: {before:?}"
    );

    let builtin = module_src("sky_view.wgsl");
    let store = "textureStore(sky_view_out, vec2<i32>(gid.xy), vec4<f32>(sky_march(r, d), 1.0));";
    assert_eq!(builtin.matches(store).count(), 1);
    let green = builtin.replace(
        store,
        "textureStore(sky_view_out, vec2<i32>(gid.xy), vec4<f32>(0.0, 0.5 * sky.view_scale, 0.0, 1.0));",
    );
    let ok = rig
        .frame
        .reload_shaders(&with_module("sky_view.wgsl", green.clone()))
        .expect("sky_view.wgsl override compiles");
    assert_eq!(ok.passes, ["sky view"]);
    rig.step(&light);
    rig.step(&light);
    let tinted = center(&rig.frame.read_rgba8());
    assert!(
        tinted[1] > tinted[0].saturating_add(40) && tinted[1] > tinted[2].saturating_add(40),
        "reloaded sky_view writes green sky: {tinted:?}"
    );

    let broken = green.replacen(
        "vec4<f32>(0.0, 0.5 * sky.view_scale, 0.0, 1.0));",
        "vec4<f32>(0.0, 0.5 * sky.view_scale, 0.0, 1.0))",
        1,
    );
    let err = rig
        .frame
        .reload_shaders(&with_module("sky_view.wgsl", broken))
        .expect_err("broken sky_view.wgsl must fail");
    assert!(
        err.message.starts_with("sky_view.wgsl:"),
        "error locates sky_view.wgsl: {}",
        err.message
    );
    assert_eq!(err.modules, ["sky_view.wgsl"]);
    rig.step(&light);
    let after_err = center(&rig.frame.read_rgba8());
    assert!(
        after_err[1] > after_err[0].saturating_add(40)
            && after_err[1] > after_err[2].saturating_add(40),
        "old sky_view pipeline keeps drawing after error: {after_err:?}"
    );

    let trans = format!("// reload-probe\n{}", module_src("sky_transmittance.wgsl"));
    let ok = rig
        .frame
        .reload_shaders(&ModuleOverrides::from([
            ("sky_view.wgsl".to_string(), green),
            ("sky_transmittance.wgsl".to_string(), trans),
        ]))
        .expect("sky_transmittance.wgsl override compiles");
    assert_eq!(ok.passes, ["sky transmittance"]);

    let back = rig
        .frame
        .reload_shaders(&ModuleOverrides::new())
        .expect("restoring sky shaders compiles");
    assert_eq!(back.passes, ["sky transmittance", "sky view"]);
    rig.step(&light);
    rig.step(&light);
    let restored = center(&rig.frame.read_rgba8());
    assert!(
        restored[2] >= restored[1],
        "built-in sky restored: {restored:?}"
    );
}

/// Hot-reloading `far_raster.wgsl` (and `far_sun.wgsl`) rebuilds the far raster render pipelines
/// and far sun compute pipeline, changes far-field pixels visibly, keeps the old pipeline on
/// error, and restores cleanly.
#[test]
fn far_raster_reloads_and_keeps_old_on_error() {
    let Some((device, queue)) =
        svet_render::test_support::any_device(128 << 20, wgpu::Features::empty())
    else {
        return;
    };
    let mut table = MaterialTable::new();
    let mut rock = Material::named("rock");
    rock.albedo = [0.45, 0.45, 0.45];
    let rock_id = table.push(rock);
    let source = svet_world::lod::PlaneBoxSource::new(rock_id).with_box(
        [220, -96, 0],
        [340, 96, 128],
        rock_id,
    );
    let near = ChunkExtent::new([0, -1, -1], [2, 1, 1]);
    let world = World::generate(near, &source, &table);
    world.generate_clip(
        1,
        ChunkExtent::new([-1, -2, -1], [5, 2, 2]),
        svet_world::lod::MipRule::Half,
        &source,
        4,
    );
    let switch = [96.0, f32::MAX, f32::MAX, f32::MAX, f32::MAX, 1024.0];
    let cfg = GpuWorldConfig {
        budget_bytes: 128 << 20,
        clip_window: 6,
        clip_records: 1024,
        clip_quads: 1 << 20,
        ..GpuWorldConfig::new(MirrorWindow::Fixed(near))
    };
    let mut gpu = GpuWorld::with_config(&device, &queue, cfg);
    gpu.set_focus(VoxelCoord([16, 0, 24]));
    gpu.set_far(1, switch);
    while svet_render::test_support::sync_now(&mut gpu, &world)
        .expect("sync")
        .pending_chunks
        > 0
        || gpu.far_stats().is_some_and(|s| s.pending > 0)
    {}

    let mut frame = Frame::new(&device, &queue, SIZE[0], SIZE[1]);
    frame.set_far_field(true, switch);
    frame.set_lighting(svet_render::settings::Lighting {
        exposure: svet_render::exposure::Exposure::Manual(0.002),
        lamp_bounce: false,
        ..Default::default()
    });
    frame
        .light_mut()
        .set_light_hooks(svet_render::settings::LightHooks {
            sky_rays_off: true,
            ..Default::default()
        });
    let sun = svet_render::sky::Body::sun([0.4, 0.3, 0.86]);
    let moon = svet_render::sky::Body::moon([-0.4, -0.3, -0.86]);
    frame.set_sky(Some(svet_render::sky::Sky::new(sun, moon)));
    let cam = Camera {
        position: svet_render::glam::Vec3::new(16.5, 0.5, 40.5),
        yaw: 0.0,
        pitch: 0.0,
        vfov: 1.0,
    };
    let light = LightSettings::default();
    let step = |f: &mut Frame| {
        f.render_once(&gpu, &cam, &light);
    };
    let read = |f: &Frame| svet_render::debug::read_rgba8(&device, &queue, f.target());
    // Initialize far_sun and far_raster pipelines.
    let _ = frame.drain_sun_terms(&gpu, cam.position.to_array());
    step(&mut frame);
    step(&mut frame);
    let drawn = frame.far_raster_reading();
    assert!(
        drawn.quads[0] > 0,
        "far raster drew level-1 quads: {drawn:?}"
    );
    let before = read(&frame);

    let builtin = module_src("far_raster.wgsl");
    let rec_write = "out.rec = vec4<u32>(in.rec, 0u, 0u, 0u);";
    assert_eq!(builtin.matches(rec_write).count(), 1);
    let cleared = builtin.replace(rec_write, "out.rec = vec4<u32>(0u, 0u, 0u, 0u);");
    let ok = frame
        .reload_shaders(&with_module("far_raster.wgsl", cleared.clone()))
        .expect("far_raster.wgsl override compiles");
    assert!(
        ok.passes.iter().any(|p| p.starts_with("far raster")),
        "far raster pass rebuilt: {:?}",
        ok.passes
    );
    step(&mut frame);
    step(&mut frame);
    let vanished = read(&frame);
    assert_ne!(
        vanished, before,
        "reloaded far_raster clears far hits so output changes"
    );

    let broken = cleared.replacen(
        "out.rec = vec4<u32>(0u, 0u, 0u, 0u);",
        "out.rec = vec4<u32>(0u, 0u, 0u, 0u)",
        1,
    );
    let err = frame
        .reload_shaders(&with_module("far_raster.wgsl", broken))
        .expect_err("broken far_raster.wgsl must fail");
    assert!(
        err.message.starts_with("far_raster.wgsl:"),
        "error locates far_raster.wgsl: {}",
        err.message
    );
    assert_eq!(err.modules, ["far_raster.wgsl"]);
    step(&mut frame);
    assert_eq!(
        read(&frame),
        vanished,
        "old far_raster pipeline keeps drawing after error"
    );

    let far_sun_ok = format!("// reload-probe\n{}", module_src("far_sun.wgsl"));
    let ok = frame
        .reload_shaders(&ModuleOverrides::from([
            ("far_raster.wgsl".to_string(), cleared),
            ("far_sun.wgsl".to_string(), far_sun_ok),
        ]))
        .expect("far_sun.wgsl override compiles");
    assert!(
        ok.passes.contains(&"far sun"),
        "far sun pass rebuilt: {:?}",
        ok.passes
    );

    let back = frame
        .reload_shaders(&ModuleOverrides::new())
        .expect("restoring far_raster.wgsl and far_sun.wgsl compiles");
    assert!(
        back.passes.iter().any(|p| p.starts_with("far raster")) && back.passes.contains(&"far sun"),
        "both far raster and far sun restored: {:?}",
        back.passes
    );
    step(&mut frame);
    step(&mut frame);
    assert_ne!(
        read(&frame),
        vanished,
        "built-in far_raster geometry restored"
    );
}
