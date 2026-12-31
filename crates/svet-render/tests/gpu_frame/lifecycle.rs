//! Plan 0226 GPU lifecycle and API ergonomics tests mounted inside `gpu_frame`.

use super::{camera, device, mirrored};
use svet_render::settings::UpscalerChoice;
use svet_render::{Frame, LightSettings, Profile, RenderSettings, VolumetricQuality};

/// Plan 0226 Phase 1: a sky-less `Frame` (`sky == None`) with `aerial == true` and active
/// `volumetrics` leaves `SKY_AERIAL` clear in `SkyUniform`, allocates `0 B` of sky LUTs or idle
/// froxel targets, and skips compiling idle froxel pipelines in `Frame::prepare_entities()`.
#[test]
fn skyless_frame_with_aerial_leaves_sky_aerial_clear_and_skips_idle_froxels() {
    const SKY_ON_BIT: u32 = 1;
    const SKY_AERIAL_BIT: u32 = 32;
    const SKY_FLAGS_OFFSET: u64 = 27 * 4;

    let Some((device, queue)) = device() else {
        return;
    };
    let gpu = mirrored(&device, &queue);
    let threads = svet_render::ThreadPlan {
        pipelines: 4,
        ..svet_render::ThreadPlan::here(None)
    };
    let mut frame = Frame::with_threads(&device, &queue, [16, 16], [16, 16], threads);
    let mut settings = RenderSettings {
        upscaler: UpscalerChoice::Off,
        ..RenderSettings::profile(Profile::Floor)
    };
    settings.lighting.lamp = false;
    assert!(settings.aerial);
    assert_eq!(settings.volumetrics, VolumetricQuality::Medium);
    frame.apply_settings(&settings);
    assert!(frame.sky().is_none());
    assert!(frame.settings().aerial);

    let before_pipes = svet_render::debug::compute_pipelines_created();
    frame.prepare_entities();
    let built_pipes = svet_render::debug::compute_pipelines_created() - before_pipes;
    let labels: Vec<&str> = svet_render::debug::pipeline_build_times(&frame)
        .into_iter()
        .map(|(l, _)| l)
        .collect();
    assert_eq!(
        built_pipes, 3,
        "sky-less prepare_entities must compile only entity hit + 2 light variants, got {labels:?}"
    );
    assert!(
        !labels.iter().any(|l| l.starts_with("froxel")),
        "sky-less prepare_entities must skip idle froxel compilation: {labels:?}"
    );

    let read_sky_flags = |f: &Frame| -> u32 {
        let b = svet_render::debug::read_buffer(
            &device,
            &queue,
            svet_render::debug::sky_uniform(f),
            SKY_FLAGS_OFFSET,
            4,
        );
        u32::from_le_bytes([b[0], b[1], b[2], b[3]])
    };

    frame.render_once(&gpu, &camera(), &LightSettings::default());
    assert_eq!(
        read_sky_flags(&frame),
        0,
        "SKY_AERIAL and SKY_ON must remain clear when sky is None"
    );
    assert!(
        svet_render::debug::sky_luts(&frame).is_none()
            && svet_render::debug::aerial_volume(&frame).is_none(),
        "sky-less frame must allocate 0 B of sky LUTs"
    );
    assert_eq!(
        svet_render::debug::froxel_bytes(&frame),
        0,
        "sky-less frame without local volumes or weather haze must allocate 0 B of froxel targets"
    );
    assert_eq!(svet_render::debug::froxel_dispatches(&frame), 0);

    // Positive control at `SKY_FLAGS_OFFSET`, followed by `set_sky(None)` clearing `SKY_AERIAL`.
    let sun = svet_render::sky::Body::sun([0.0, 0.0, 1.0]);
    let moon = svet_render::sky::Body::moon([0.0, 0.0, -1.0]);
    frame.set_sky(Some(svet_render::sky::Sky::new(sun, moon)));
    frame.render_once(&gpu, &camera(), &LightSettings::default());
    assert_eq!(
        read_sky_flags(&frame) & (SKY_ON_BIT | SKY_AERIAL_BIT),
        SKY_ON_BIT | SKY_AERIAL_BIT,
        "SKY_ON | SKY_AERIAL must raise when sky is Some and aerial is true"
    );
    frame.set_sky(None);
    assert!(frame.settings().aerial);
    frame.render_once(&gpu, &camera(), &LightSettings::default());
    assert_eq!(
        read_sky_flags(&frame) & SKY_AERIAL_BIT,
        0,
        "set_sky(None) must clear SKY_AERIAL even with aerial == true"
    );
    assert_eq!(svet_render::debug::froxel_dispatches(&frame), 0);
}
