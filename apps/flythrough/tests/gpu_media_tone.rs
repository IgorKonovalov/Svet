//! The media section in both of the composite's variants (ADR-0030): at an outdoor pose with
//! the aerial perspective and the far fit on, the display composite and FSR 2's tone pass (the
//! upscaler bypassed, scale 1) agree byte for byte, so the section sits ahead of the variant
//! select. Lavapipe.

mod support;

use support::media::{Outdoor, media};
use svet_render::test_support::{FrameOnce, FrameSetters};
use svet_render::{LightSettings, settings::LightingResolution};

#[test]
fn the_tone_pass_reproduces_the_composites_bytes_under_the_media() {
    let Some(rig) = Outdoor::new(1) else {
        return;
    };
    let mut f = rig.frame(media(true, true), 2e-4);
    f.set_resolution(LightingResolution::Full);
    f.render(&rig.gpu, &rig.camera, &LightSettings::default());
    let want = svet_render::debug::read_rgba8(&rig.device, &rig.queue, f.target());
    f.set_upscaler_kind(support::rigs::fsr2_kind());
    f.fsr2_mut().expect("FSR mode").set_bypass(true);
    f.render(&rig.gpu, &rig.camera, &LightSettings::default());
    let got = svet_render::debug::read_rgba8(&rig.device, &rig.queue, f.target());
    let differing = want.iter().zip(&got).filter(|(a, b)| a != b).count();
    let lit = want.chunks(4).filter(|p| p[..3] != [0, 0, 0]).count();
    println!("{differing} bytes differ, {lit} lit pixels");
    assert!(lit > 0, "the pose renders something");
    assert_eq!(differing, 0, "the tone pass differs from the composite");
}
