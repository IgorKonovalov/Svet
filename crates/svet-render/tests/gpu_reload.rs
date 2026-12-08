//! `Frame::reload_shaders` on the software adapter: a clean override of `composite.wgsl` is
//! swapped in, a broken one is an error that leaves the old pipelines drawing, and the built-in
//! text swaps back. The world is a cavity carved in solid rock (`test_support::WorldRig`).

use svet_render::test_support::{FrameSetters, WorldRig, camera_looking_x};
use svet_render::{LightSettings, ModuleOverrides, SHADER_MODULES, settings::UpscalerKind};
use svet_world::{
    ChunkExtent, EditOp, FIXED_ONE, Material, MaterialTable, Mode, UniformSource, World,
    center_of_voxel,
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

fn composite() -> &'static str {
    SHADER_MODULES
        .iter()
        .find(|(n, _)| *n == "composite.wgsl")
        .expect("composite.wgsl is listed")
        .1
}

fn with_composite(text: String) -> ModuleOverrides {
    ModuleOverrides::from([("composite.wgsl".to_string(), text)])
}

/// The 1-based line of `text` holding `needle`.
fn line_of(text: &str, needle: &str) -> usize {
    text.lines()
        .position(|l| l.contains(needle))
        .expect("the needle is in the text")
        + 1
}

/// On the cavity at 64 x 48, after 16 frames: an override of `composite.wgsl` whose last store
/// writes magenta returns `Ok` naming the two passes that join it (`downsample`, `composite`)
/// and the next frame's image is magenta at every pixel; an override missing a semicolon
/// returns `Err` whose message leads with `composite.wgsl:<the brace's line>: expected ;` and the next
/// frame is byte-identical to the one before; the clean override again changes nothing
/// (`Ok`, no pass); the built-in text swaps back (`Ok`, the same two passes) and the image is
/// no longer magenta. With FSR 2 on, the composite's FSR 2 variant joins the reload.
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
    assert_eq!(ok.passes, ["downsample", "composite"]);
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
    assert_eq!(back.passes, ["downsample", "composite"]);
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
    assert_eq!(fsr.passes, ["downsample", "composite", "composite hdr"]);
}
