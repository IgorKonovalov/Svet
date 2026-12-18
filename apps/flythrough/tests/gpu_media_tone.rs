//! The media section in both of the composite's variants (ADR-0030): at an outdoor pose with
//! the aerial perspective on, the display composite and FSR 2's tone pass (the upscaler
//! bypassed, scale 1) agree within 1/255 per channel (`r.color`, `rgba16float`, Plan 0149
//! Phase 3), so the section sits ahead of the variant select. Lavapipe.

use flythrough::test_support as support;

use support::media::Outdoor;
use svet_render::LightSettings;
use svet_render::test_support::{FrameOnce, FrameSetters};

#[test]
fn the_tone_pass_reproduces_the_composites_bytes_under_the_media() {
    let Some(rig) = Outdoor::new(1) else {
        return;
    };
    let mut f = rig.frame(true, 2e-4);
    f.render(&rig.gpu, &rig.camera, &LightSettings::default());
    let want = svet_render::debug::read_rgba8(&rig.device, &rig.queue, f.target());
    f.set_upscaler_kind(support::rigs::fsr2_kind());
    f.fsr2_mut().expect("FSR mode").set_bypass(true);
    f.render(&rig.gpu, &rig.camera, &LightSettings::default());
    let got = svet_render::debug::read_rgba8(&rig.device, &rig.queue, f.target());
    let mut differing = 0usize;
    let mut over_one = 0usize;
    let mut max_diff = 0u8;
    for (&a, &b) in want.iter().zip(&got) {
        let d = a.abs_diff(b);
        if d > 0 {
            differing += 1;
            max_diff = max_diff.max(d);
            if d > 1 {
                over_one += 1;
            }
        }
    }
    let lit = want.chunks(4).filter(|p| p[..3] != [0, 0, 0]).count();
    println!("{differing} bytes differ (max_diff={max_diff}, >1={over_one}), {lit} lit pixels");
    assert!(lit > 0, "the pose renders something");
    assert_eq!(
        over_one, 0,
        "the tone pass differs from the composite by more than 1/255 (max_diff={max_diff})"
    );
}
