//! Plan 0220 Phase 2 GPU tests: `DeviceHealth` latching on uncaptured `wgpu` validation errors
//! and `device.destroy()`, and panic-free fallible readback / staging-belt / HUD recovery after
//! device loss.

use super::{camera, floor, mirror_of, timed_device};
use svet_render::{DeviceFault, DeviceHealth, Frame, HudOverlay, LightSettings, PassTimer, wgpu};
use svet_world::{EditOp, FIXED_ONE, Fixed3, Mode};

/// Plan 0220 Phase 2: `DeviceHealth::register` intercepts an uncaptured validation error without
/// panicking (`DeviceFault::UncapturedError`), then latches `DeviceFault::Lost` on
/// `device.destroy()` and degrades subsequent `ExposurePass`, `ReadbackRing` (`PassTimer`),
/// `debug::try_read_*` / `read_*`, `HudOverlay`, and `GpuWorld` staging-belt calls cleanly to
/// `None` / zeros without panicking.
#[test]
fn uncaptured_error_and_device_destroy_latch_health_and_degrade_readbacks_cleanly() {
    let Some((device, queue)) = timed_device() else {
        return;
    };
    let health = DeviceHealth::register(&device);
    assert!(health.is_healthy());
    assert_eq!(health.fault(), None);

    let world = floor();
    let mut gpu = mirror_of(&device, &queue, &world);
    let mut frame = Frame::new(&device, &queue, 16, 16);
    let mut hud = HudOverlay::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm, 1);
    let timer = PassTimer::new(&device, &queue);
    let cam = camera();
    let light = LightSettings::default();

    // Two healthy frames populate both the exposure readback ring and the pass timer ring.
    for _ in 0..2 {
        let p = frame.params(&gpu, &cam, &light);
        let mut enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
        frame.encode(&mut enc, &gpu, &p, None);
        if let Some(t) = timer.as_ref() {
            {
                let _pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("health timed"),
                    timestamp_writes: Some(t.writes()),
                });
            }
            t.resolve(&mut enc);
        }
        queue.submit([enc.finish()]);
        frame.advance();
    }
    let _ = device.poll(wgpu::PollType::wait_indefinitely());
    let (healthy_exp, _, _, _) = PassTimer::poll_readbacks(&frame, timer.as_ref(), None, false);
    assert!(
        healthy_exp.is_some(),
        "healthy device should map an exposure readout before fault injection"
    );
    let healthy_px = svet_render::debug::try_read_rgba8(&device, &queue, frame.target());
    assert_eq!(
        healthy_px.as_ref().map(Vec::len),
        Some(16 * 16 * 4),
        "healthy try_read_rgba8 returns 16x16 RGBA8 bytes"
    );

    // 1. Trigger a real uncaptured validation error (no error scope pushed): copying 32 bytes out
    // of a 16-byte buffer triggers wgpu's uncaptured validation callback instead of panicking.
    let small_src = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("fault src 16B"),
        size: 16,
        usage: wgpu::BufferUsages::COPY_SRC,
        mapped_at_creation: false,
    });
    let dst_32 = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("fault dst 32B"),
        size: 32,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut bad_enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    bad_enc.copy_buffer_to_buffer(&small_src, 0, &dst_32, 0, 32);
    queue.submit([bad_enc.finish()]);
    let _ = device.poll(wgpu::PollType::Poll);

    assert!(!health.is_healthy());
    match health.fault() {
        Some(DeviceFault::UncapturedError { ref message }) => {
            assert!(
                !message.is_empty(),
                "uncaptured error message must be populated"
            );
        }
        other => panic!("expected DeviceFault::UncapturedError, got {other:?}"),
    }

    // 2. Queue one more frame + timer resolve so both rings hold unmapped `Copied` slots, then
    // destroy the device and verify `DeviceFault::Lost` latches and every readback / staging path
    // degrades cleanly without panicking.
    let p = frame.params(&gpu, &cam, &light);
    let mut pre_destroy = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    frame.encode(&mut pre_destroy, &gpu, &p, None);
    if let Some(t) = timer.as_ref() {
        {
            let _pass = pre_destroy.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("pre-destroy timed"),
                timestamp_writes: Some(t.writes()),
            });
        }
        t.resolve(&mut pre_destroy);
    }
    queue.submit([pre_destroy.finish()]);
    frame.advance();

    device.destroy();
    let _ = device.poll(wgpu::PollType::wait_indefinitely());

    assert!(!health.is_healthy());
    match health.fault() {
        Some(DeviceFault::Lost { ref reason }) => {
            assert!(!reason.is_empty(), "device-lost reason must be populated");
        }
        other => panic!("expected DeviceFault::Lost after device.destroy(), got {other:?}"),
    }

    let (lost_exp, lost_timer_ms, _, _) =
        PassTimer::poll_readbacks(&frame, timer.as_ref(), None, false);
    assert_eq!(
        lost_exp, None,
        "exposure readback ring must degrade to None after device.destroy()"
    );
    assert_eq!(
        lost_timer_ms, None,
        "pass timer non-blocking readback must degrade to None after device.destroy()"
    );
    if let Some(t) = timer.as_ref() {
        assert_eq!(t.try_read_all_ms(), None);
        assert_eq!(t.read_all_ms(), vec![0.0]);
    }

    assert_eq!(
        svet_render::debug::try_read_buffer(&device, &queue, &dst_32, 0, 32),
        None
    );
    assert_eq!(
        svet_render::debug::try_read_rgba8(&device, &queue, frame.target()),
        None
    );
    assert_eq!(
        svet_render::debug::read_buffer(&device, &queue, &dst_32, 0, 32),
        vec![0u8; 32]
    );
    assert_eq!(
        svet_render::debug::read_rgba8(&device, &queue, frame.target()),
        vec![0u8; 16 * 16 * 4]
    );

    // Staging belt (`gpu_world/stage.rs`) and HUD (`hud.rs`) must also tolerate a lost device
    // without panicking.
    let (mut writer, _) = world.into_writer();
    writer
        .apply(&EditOp::sphere(
            Fixed3::voxels([16, 16, 16]),
            4 * FIXED_ONE,
            Mode::Carve,
        ))
        .expect("carve");
    let mut post_enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    let _ = gpu.sync(writer.world(), &mut post_enc);
    let view = frame
        .target()
        .create_view(&wgpu::TextureViewDescriptor::default());
    hud.set_text(&[b"lost"]);
    hud.encode(&mut post_enc, &view, 16, 16);
    let _post_hud = HudOverlay::new(&device, &queue, wgpu::TextureFormat::Rgba8Unorm, 1);
}
