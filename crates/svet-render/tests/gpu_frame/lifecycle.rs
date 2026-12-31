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

/// Plan 0226 Phase 3: `GpuWorld::set_focus` and `Frame::invalidate` accept both `[i32; 3]` and
/// `VoxelCoord`, `Frame::invalidate_edit` records identical invalidation boxes (with
/// `edit.aabb == None` a no-op), and `Frame::resize_output` preserves `RenderScale::Two` under
/// `Profile::Floor` (`UpscalerChoice::Fsr2`) while treating identical-size repeat calls as a
/// history-preserving no-op.
#[test]
fn focus_invalidate_edit_and_resize_output_preserve_coords_boxes_and_fsr2_scale() {
    use svet_render::settings::RenderScale;
    use svet_render::{GpuWorld, GpuWorldConfig, MirrorWindow};
    use svet_world::{
        ChunkCoord, ChunkExtent, EditOp, Fixed3, Material, MaterialTable, Mode, UniformSource,
        VoxelCoord, World,
    };

    let Some((device, queue)) = device() else {
        return;
    };

    let mut table = MaterialTable::new();
    let stone = table.push(Material::named("stone"));
    let (mut writer, _residency) = World::generate(
        ChunkExtent::new([-1, -1, -1], [2, 2, 2]),
        &UniformSource(stone),
        &table,
    )
    .into_writer();
    let edit = writer
        .apply(&EditOp::box_(
            Fixed3::voxels([1, 2, 3]),
            Fixed3::voxels([5, 6, 7]),
            Mode::Carve,
        ))
        .expect("carve box");
    let (lo, hi) = (VoxelCoord([1, 2, 3]), VoxelCoord([4, 5, 6]));
    assert_eq!(edit.aabb, Some((lo, hi)));
    let noop_edit = writer
        .apply(&EditOp::box_(
            Fixed3::voxels([1, 2, 3]),
            Fixed3::voxels([5, 6, 7]),
            Mode::Carve,
        ))
        .expect("repeat carve is air no-op");
    assert_eq!(noop_edit.aabb, None);
    let world = std::sync::Arc::clone(writer.world());

    // 1. `GpuWorld::set_focus` accepts both `[i32; 3]` and `VoxelCoord` and focuses chunk [0, 0, 0].
    let follow_cfg = GpuWorldConfig {
        budget_bytes: 32 << 20,
        ..GpuWorldConfig::new(MirrorWindow::Follow { side: 1 })
    };
    let mut gpu_arr = GpuWorld::with_config(&device, &queue, follow_cfg);
    gpu_arr.set_focus([100, 100, 100]);
    gpu_arr.sync_and_submit(&world).expect("sync [1, 1, 1]");
    assert_eq!(gpu_arr.window().min, ChunkCoord([1, 1, 1]));
    gpu_arr.set_focus([32, 32, 16]);
    gpu_arr
        .sync_and_submit(&world)
        .expect("sync [0, 0, 0] via [i32; 3]");

    let mut gpu_coord = GpuWorld::with_config(&device, &queue, follow_cfg);
    gpu_coord.set_focus(VoxelCoord([100, 100, 100]));
    gpu_coord.sync_and_submit(&world).expect("sync [1, 1, 1]");
    gpu_coord.set_focus(VoxelCoord([32, 32, 16]));
    gpu_coord
        .sync_and_submit(&world)
        .expect("sync [0, 0, 0] via VoxelCoord");

    assert_eq!(gpu_arr.window().min, ChunkCoord([0, 0, 0]));
    assert_eq!(gpu_arr.window(), gpu_coord.window());
    assert!(gpu_arr.is_mirrored(ChunkCoord([0, 0, 0])));
    assert!(gpu_coord.is_mirrored(ChunkCoord([0, 0, 0])));

    // 2. `invalidate([i32; 3], ...)`, `invalidate(VoxelCoord, ...)` and `invalidate_edit(&edit)`
    //    record identical invalidation boxes, and `edit.aabb == None` is a no-op.
    let threads = svet_render::ThreadPlan {
        pipelines: 4,
        ..svet_render::ThreadPlan::here(None)
    };
    let mut frame = Frame::with_threads(&device, &queue, [32, 18], [64, 36], threads);
    let mut settings = RenderSettings::enclosed(Profile::Floor);
    settings.lighting.lamp = false;
    frame.apply_settings(&settings);
    assert_eq!(frame.settings().upscaler, UpscalerChoice::Fsr2);
    assert_eq!(frame.settings().scale, RenderScale::Two);

    let cam = camera();
    let lamp = LightSettings::default();

    frame.restart_as_new();
    frame.invalidate([1, 2, 3], [4, 5, 6]);
    frame.render_once(&gpu_arr, &cam, &lamp);
    let boxes_arr = svet_render::debug::dig_held_boxes(&frame);

    frame.restart_as_new();
    frame.invalidate(lo, hi);
    frame.render_once(&gpu_arr, &cam, &lamp);
    let boxes_coord = svet_render::debug::dig_held_boxes(&frame);

    frame.restart_as_new();
    frame.invalidate_edit(&noop_edit);
    assert!(
        svet_render::debug::dig_held_boxes(&frame).is_empty(),
        "edit.aabb == None must record no invalidation box"
    );
    frame.render_once(&gpu_arr, &cam, &lamp);
    assert!(
        svet_render::debug::dig_held_boxes(&frame).is_empty(),
        "edit.aabb == None must hold no dig box after encode"
    );

    frame.restart_as_new();
    frame.invalidate_edit(&edit);
    frame.render_once(&gpu_arr, &cam, &lamp);
    let boxes_edit = svet_render::debug::dig_held_boxes(&frame);

    assert_eq!(boxes_arr.len(), 1);
    assert_eq!(boxes_arr[0].0, [[1, 2, 3], [4, 5, 6]]);
    assert_eq!(boxes_arr, boxes_coord);
    assert_eq!(boxes_arr, boxes_edit);

    // 3. `resize_output` preserves `RenderScale::Two` under `Profile::Floor` (`UpscalerChoice::Fsr2`),
    //    and an identical-size repeat call preserves active temporal history and `history_restarts()`.
    frame.render_once(&gpu_arr, &cam, &lamp);
    let (hist_flags_before, _) = svet_render::debug::last_encoded_flags(&frame);
    assert_ne!(
        hist_flags_before & 0b11,
        0,
        "temporal and upscaler history must be active before identical-size resize_output"
    );
    let restarts_at_64 = svet_render::debug::history_restarts(&frame);
    frame.resize_output([64, 36]);
    assert_eq!(
        svet_render::debug::history_restarts(&frame),
        restarts_at_64,
        "identical-size resize_output must not increment history_restarts"
    );
    frame.render_once(&gpu_arr, &cam, &lamp);
    let (hist_flags_after, _) = svet_render::debug::last_encoded_flags(&frame);
    assert_eq!(
        hist_flags_after & 0b11,
        0b11,
        "identical-size resize_output must keep lighting and upscaler history valid"
    );

    frame.resize_output([1920, 1080]);
    assert_eq!(frame.output_size(), [1920, 1080]);
    assert_eq!(frame.internal_size(), [960, 540]);
    assert_eq!(frame.settings().scale, RenderScale::Two);
    let restarts_at_1080p = svet_render::debug::history_restarts(&frame);
    assert_eq!(restarts_at_1080p, restarts_at_64 + 1);

    frame.resize_output([1920, 1080]);
    assert_eq!(frame.output_size(), [1920, 1080]);
    assert_eq!(frame.internal_size(), [960, 540]);
    assert_eq!(frame.settings().scale, RenderScale::Two);
    assert_eq!(
        svet_render::debug::history_restarts(&frame),
        restarts_at_1080p,
        "repeat resize_output([1920, 1080]) must preserve history_restarts"
    );
}
