//! The editor's GPU tests on the software adapter (lavapipe):
//! - `egui_gpu_timer_reads_nonzero_ms` (Plan 0164 Phase 1, `< 25 s` on lavapipe): runs `Editor`
//!   over a minimal `InspectApp` and verifies non-zero `egui-wgpu` GPU `PassTimer` readout.
//! - `overlays_pin_ab_split_and_top_down_contour_on_lavapipe` (Plan 0164 Phase 3, `< 25 s` on
//!   lavapipe): verifies pinning reference frame A, splitting at `0.5` (left = A, right = live B),
//!   and toggling the top-down elevation/contour map view.
//! - `streamed_ruins_editor_settles_and_throttles_idle_redraws` (Plan 0164 Phase 4b, `< 15 s` on
//!   lavapipe): drives a real streamed `Flythrough` (`--source ruins`) wrapped in `Editor`,
//!   verifying `is_settled` and `is_idle_throttled` engage once residency and bake queue drain
//!   (even while far/mid-band chunks hold coarse records), `plan_redraw` drops to `<= 2` redraws
//!   per `1.5 s` of simulated idle time, and input / inspect commands wake immediately.
//! - `the_scene_rect_is_the_runs_target` (Plan 0138 Phase 1, soak): renders `Flythrough` into
//!   the scene panel's target and checks the scene's texels reach the surface byte for byte.

use flythrough::app::Flythrough;
use std::time::{Duration, Instant};
use svet_app::shell::{RedrawPlan, plan_redraw};
use svet_app::winit::event::MouseButton;
use svet_app::{App, Flow, Gpu, Input, Pacing};
use svet_assets::vox::{VoxMaterial, VoxMaterialKind};
use svet_assets::{VoxFile, VoxModel};
use svet_editor::app::{Editor, IDLE_HEARTBEAT, InspectApp, Layout, ViewportEvent};
use svet_editor::ui::overlay::DIVIDER_COLOR;
use svet_render::wgpu;
use svet_runtime::inspect::{ElevationGrid, Glance, Host, Session};

/// The surface: 640 x 360, `Rgba8Unorm` as the headless shell makes it.
const SIZE: [u32; 2] = [640, 360];
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// The frames drawn before the read: the run's first draws its loading screen; the third is
/// the world's.
const FRAMES: u32 = 3;

/// The bytes of `texture` (`Rgba8Unorm`, `size`), rows tight.
fn read(gpu: &Gpu, texture: &wgpu::Texture, size: [u32; 2]) -> Vec<u8> {
    let row = size[0] * 4;
    let padded =
        row.div_ceil(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT) * wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let buffer = gpu.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("read back"),
        size: u64::from(padded * size[1]),
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    let mut encoder = gpu
        .device
        .create_command_encoder(&wgpu::CommandEncoderDescriptor::default());
    encoder.copy_texture_to_buffer(
        texture.as_image_copy(),
        wgpu::TexelCopyBufferInfo {
            buffer: &buffer,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded),
                rows_per_image: Some(size[1]),
            },
        },
        wgpu::Extent3d {
            width: size[0],
            height: size[1],
            depth_or_array_layers: 1,
        },
    );
    gpu.queue.submit([encoder.finish()]);
    buffer
        .slice(..)
        .map_async(wgpu::MapMode::Read, |r| r.expect("maps"));
    gpu.device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("polls");
    let data = buffer.slice(..).get_mapped_range().expect("mapped");
    let mut out = Vec::with_capacity((row * size[1]) as usize);
    for y in 0..size[1] {
        let start = (y * padded) as usize;
        out.extend_from_slice(&data[start..start + row as usize]);
    }
    out
}

/// Verifies `composed` matches `target` outside `editor`'s recorded `egui` overlay rects and that
/// the top-right timing pill paints visible pixels over `composed`.
fn assert_composed_pills(
    editor: &Editor<Flythrough>,
    target: &[u8],
    composed: &[u8],
    [x, y, w, h]: [u32; 4],
) {
    let timing_rect = editor
        .timing_pill_rect()
        .expect("top-right timing pill must be drawn");
    let mut overlay_rects: Vec<egui::Rect> = editor.pill_rects().to_vec();
    if let Some(r) = editor.overlay().last_bar_rect {
        overlay_rects.push(r);
    }
    if let Some(r) = editor.gizmo_rect() {
        overlay_rects.push(r);
    }
    let mut differ = Vec::new();
    let mut timing_changed = 0usize;
    for row in 0..h {
        let a = &target[(row * w * 4) as usize..((row + 1) * w * 4) as usize];
        let start = (((y + row) * SIZE[0] + x) * 4) as usize;
        let b = &composed[start..start + (w * 4) as usize];
        for (col, (p, q)) in a.chunks(4).zip(b.chunks(4)).enumerate() {
            if p != q {
                let pt = egui::pos2((x + col as u32) as f32 + 0.5, (y + row) as f32 + 0.5);
                if timing_rect.expand(2.0).contains(pt) {
                    timing_changed += 1;
                }
                if !overlay_rects.iter().any(|r| r.expand(2.0).contains(pt)) {
                    differ.push((col, row));
                }
            }
        }
    }
    assert_eq!(
        differ.len(),
        0,
        "scene pixels outside egui viewport overlays differed, first {:?}",
        differ.iter().take(8).collect::<Vec<_>>()
    );
    assert!(
        timing_changed > 0,
        "egui top-right timing pill must draw pixels over the composed surface"
    );
}

/// Plan 0169 Phase 3 (replaces Plan 0138's 24-row top skip hack):
/// 1. With `InspectApp::set_embedded(true)`, the offscreen `scene_texture` contains zero bitmap
///    `HudOverlay` glyphs across 100 % of pixels (exact byte-for-byte match against `frame_target`,
///    with zero skipped rows).
/// 2. `egui` draws the top-right timing pill over the composed surface, while pixels outside the
///    recorded `egui` pill/overlay/gizmo rects match `scene_texture` byte for byte.
/// 3. Toggling `F11` hides all panels and viewport pills so the composed surface matches the bare
///    scene byte for byte across 100 % of `640 x 360` pixels.
/// 4. Control check: switching `set_embedded(false)` restores `Flythrough`'s bitmap `HudOverlay`,
///    making `scene_texture` differ from `frame_target`.
#[test]
#[ignore = "soak"]
fn the_scene_rect_is_the_runs_target() {
    let Some(adapter) = svet_render::test_support::software_adapter() else {
        return;
    };
    let args = flythrough::cli::parse_args_from(
        [
            "--headless",
            "--level",
            "--lamp",
            "on",
            "--hud",
            "--render",
            "window",
            "--pre-roll",
            "off",
            "--near",
            "0",
            "--coarse",
            "0",
        ]
        .map(String::from)
        .to_vec(),
    )
    .expect("parses");
    let fly: Flythrough =
        flythrough::setup::flythrough(flythrough::app::start_clock(), args).expect("flythrough");
    let layout = Layout {
        top: 24.0,
        tools: 0.0,
        bottom: 120.0,
        dock: 0.0,
        left: 0.0,
        right: 256.0,
        resizable: false,
    };
    let mut editor = Editor::with_layout(fly, layout);
    let (features, limits) = editor.device_request(&adapter);
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_features: features,
        required_limits: limits,
        ..Default::default()
    }))
    .expect("a device");
    let gpu = Gpu {
        adapter,
        device,
        queue,
        surface_format: FORMAT,
        surface_color_space: None,
        size: SIZE,
    };
    editor.init(&gpu);
    let surface = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("surface"),
        size: wgpu::Extent3d {
            width: SIZE[0],
            height: SIZE[1],
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = surface.create_view(&wgpu::TextureViewDescriptor::default());
    let input = Input::default();
    for _ in 0..FRAMES {
        editor.frame(&gpu, &input, 1.0 / 60.0, &view);
    }
    let [x, y, w, h] = editor.scene_rect();
    assert_eq!([x, y, w, h], [0, 24, 384, 216]);
    let scene = editor.scene_texture().expect("the scene target");
    assert_eq!([scene.width(), scene.height()], [w, h]);
    let bare_frame = editor.app().frame_target().expect("bare frame target");
    assert_eq!([bare_frame.width(), bare_frame.height()], [w, h]);

    // 1. Zero bitmap HudOverlay glyphs across 100 % of scene_texture (no 24-row top skip).
    let target = read(&gpu, scene, [w, h]);
    let bare = read(&gpu, bare_frame, [w, h]);
    assert_eq!(
        target, bare,
        "embedded scene_texture must match bare pre-HUD frame byte for byte across 100% of pixels"
    );
    assert!(target.chunks(4).any(|p| p != &target[..4]));

    // 2. Composed surface shows the egui top-right timing pill and matches scene_texture outside
    //    the recorded egui viewport pill/overlay/gizmo rects.
    let composed = read(&gpu, &surface, SIZE);
    assert_composed_pills(&editor, &target, &composed, [x, y, w, h]);
    let (px, py) = (x + w + 4, y + h / 2);
    let at = ((py * SIZE[0] + px) * 4) as usize;
    assert_eq!(composed[at..at + 4], editor.panel_fill());

    // 3. F11 pure view: hides all panels and pills; composed matches bare scene across 100 % of pixels.
    editor.toggle_full();
    editor.frame(&gpu, &input, 1.0 / 60.0, &view);
    assert_eq!(editor.scene_rect(), [0, 0, SIZE[0], SIZE[1]]);
    assert!(editor.pill_rects().is_empty());
    assert!(editor.timing_pill_rect().is_none());
    let full_scene = read(&gpu, editor.scene_texture().expect("full scene"), SIZE);
    let full_bare = read(&gpu, editor.app().frame_target().expect("full bare"), SIZE);
    let full_composed = read(&gpu, &surface, SIZE);
    assert_eq!(
        full_scene, full_bare,
        "F11 scene_texture must match bare frame"
    );
    assert_eq!(
        full_composed, full_bare,
        "F11 composed surface must match bare scene byte for byte across 100% of pixels"
    );

    // 4. Control proof: disabling embedded restores Flythrough's bitmap HudOverlay onto scene_texture.
    editor.app_mut().set_embedded(false);
    editor.frame(&gpu, &input, 1.0 / 60.0, &view);
    let hud_scene = read(&gpu, editor.scene_texture().expect("hud scene"), SIZE);
    let hud_bare = read(&gpu, editor.app().frame_target().expect("hud bare"), SIZE);
    assert_ne!(
        hud_scene, hud_bare,
        "non-embedded Flythrough with --hud on must draw bitmap HudOverlay glyphs"
    );

    let egui_ms = editor
        .read_egui_gpu_ms()
        .expect("egui GPU pass timer on lavapipe");
    assert!(
        egui_ms > 0.0 && egui_ms.is_finite(),
        "expected non-zero finite egui GPU pass time, got {egui_ms}"
    );
}

struct SolidHost;

impl Host for SolidHost {
    fn contour(&mut self, size: u32, step: u32) -> Option<ElevationGrid> {
        let mut heights = Vec::with_capacity((size * size) as usize);
        let mut z_max = 0;
        for y in 0..size {
            for x in 0..size {
                let z = ((x + y) * 3) as i32;
                z_max = z_max.max(z);
                heights.push(Some(z));
            }
        }
        Some(ElevationGrid {
            size,
            step,
            origin: [-32, -32],
            range: [0, z_max],
            heights,
        })
    }
}

/// Lightweight `InspectApp` clearing the offscreen scene texture to a solid colour and answering
/// `svet-inspect` `contour` queries so GPU editor tests verify `egui-wgpu` timing and overlays
/// without building a full voxel world.
struct SolidApp {
    color: wgpu::Color,
    host: SolidHost,
    frame_counter: std::sync::atomic::AtomicU64,
}

impl SolidApp {
    fn new(color: wgpu::Color) -> Self {
        Self {
            color,
            host: SolidHost,
            frame_counter: std::sync::atomic::AtomicU64::new(0),
        }
    }
}

impl App for SolidApp {
    fn init(&mut self, _gpu: &Gpu) {}

    fn frame(&mut self, gpu: &Gpu, _input: &Input, _dt: f32, surface: &wgpu::TextureView) -> Flow {
        self.frame_counter
            .fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let mut enc = gpu
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("solid scene"),
            });
        {
            let _pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("solid scene"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: surface,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(self.color),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
        }
        gpu.queue.submit([enc.finish()]);
        Flow::Continue
    }
}

impl InspectApp for SolidApp {
    fn inspect_line(&mut self, session: &mut Session, line: &str, out: &mut Vec<String>) {
        session.handle(line, &mut self.host, out);
    }

    fn glance(&self, dt: f32) -> Option<Glance> {
        Some(Glance {
            frame_ms: dt * 1e3,
            main_ms: 0.5,
            bake_ms: None,
            gpu_ms: None,
        })
    }

    fn held(&self) -> Option<(bool, u64)> {
        Some((true, 0))
    }

    fn camera_basis(&self) -> Option<[[f32; 3]; 3]> {
        None
    }

    fn notice(&self) -> Option<&str> {
        None
    }

    fn is_settled(&self) -> bool {
        true
    }

    fn latest_timing(
        &self,
        egui_gpu_ms: Option<f32>,
    ) -> Option<svet_runtime::profiler::TimingSample> {
        let mut gpu_passes: Vec<svet_runtime::profiler::GpuPassSample> = svet_render::FRAME_PASSES
            .iter()
            .enumerate()
            .map(|(i, &name)| {
                svet_runtime::profiler::GpuPassSample::new(name, 0.1 + i as f32 * 0.02)
            })
            .collect();
        if let Some(ms) = egui_gpu_ms {
            gpu_passes.push(svet_runtime::profiler::GpuPassSample::new("egui", ms));
        }
        Some(svet_runtime::profiler::TimingSample {
            index: self
                .frame_counter
                .load(std::sync::atomic::Ordering::Relaxed),
            wall_ms: 16.6,
            main_ms: 3.2,
            bake_ms: Some(0.8),
            cpu: svet_runtime::profiler::CpuStages {
                update_ms: 0.1,
                poll_ms: 0.2,
                events_ms: 0.1,
                sync_ms: 0.4,
                bake_queue_ms: 0.5,
                prepare_ms: 0.6,
                encode_ms: 0.9,
                submit_ms: 0.25,
                after_ms: 0.15,
                waiting_ms: 13.4,
            },
            gpu_passes,
            bake_gpu_ms: Some(0.45),
        })
    }
}

/// Plan 0164 Phase 1: `Editor` instruments the `egui-wgpu` render pass with `PassTimer` and
/// reads back a finite, non-zero GPU pass duration on lavapipe (`< 25 s`).
#[test]
fn egui_gpu_timer_reads_nonzero_ms() {
    let Some(adapter) = svet_render::test_support::software_adapter() else {
        return;
    };
    let mut editor = Editor::new(SolidApp::new(wgpu::Color {
        r: 0.1,
        g: 0.3,
        b: 0.6,
        a: 1.0,
    }));
    let (features, limits) = editor.device_request(&adapter);
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_features: features,
        required_limits: limits,
        ..Default::default()
    }))
    .expect("a device");
    assert!(
        device.features().contains(wgpu::Features::TIMESTAMP_QUERY),
        "software adapter (lavapipe) must expose TIMESTAMP_QUERY for egui GPU pass timing"
    );
    let gpu = Gpu {
        adapter,
        device,
        queue,
        surface_format: FORMAT,
        surface_color_space: None,
        size: SIZE,
    };
    editor.init(&gpu);
    let surface = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("surface"),
        size: wgpu::Extent3d {
            width: SIZE[0],
            height: SIZE[1],
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = surface.create_view(&wgpu::TextureViewDescriptor::default());
    let input = Input::default();
    for _ in 0..FRAMES {
        editor.frame(&gpu, &input, 1.0 / 60.0, &view);
    }
    let ms = editor
        .read_egui_gpu_ms()
        .expect("egui PassTimer should be active");
    assert!(
        ms > 0.0 && ms.is_finite(),
        "expected non-zero finite egui GPU pass duration, got {ms}"
    );
    assert_eq!(editor.egui_gpu_ms(), Some(ms));
}

/// Plan 0164 Phase 3: pinning reference frame A, splitting at `0.5` (left half matches pinned A,
/// right half matches live B, divider drawn at midpoint), and toggling the top-down contour view
/// on lavapipe (`< 25 s`).
#[test]
fn overlays_pin_ab_split_and_top_down_contour_on_lavapipe() {
    let Some(adapter) = svet_render::test_support::software_adapter() else {
        return;
    };
    let blue = wgpu::Color {
        r: 0.1,
        g: 0.3,
        b: 0.6,
        a: 1.0,
    };
    let orange = wgpu::Color {
        r: 0.9,
        g: 0.5,
        b: 0.1,
        a: 1.0,
    };
    let layout = Layout {
        top: 24.0,
        tools: 0.0,
        bottom: 24.0,
        dock: 0.0,
        left: 0.0,
        right: 200.0,
        resizable: false,
    };
    let mut editor = Editor::with_layout(SolidApp::new(blue), layout);
    let (features, limits) = editor.device_request(&adapter);
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_features: features,
        required_limits: limits,
        ..Default::default()
    }))
    .expect("a device");
    let gpu = Gpu {
        adapter,
        device,
        queue,
        surface_format: FORMAT,
        surface_color_space: None,
        size: SIZE,
    };
    editor.init(&gpu);
    let surface = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("surface"),
        size: wgpu::Extent3d {
            width: SIZE[0],
            height: SIZE[1],
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = surface.create_view(&wgpu::TextureViewDescriptor::default());
    let input = Input::default();

    // Frame 1: settle layout and pin BLUE as reference frame A.
    editor.frame(&gpu, &input, 1.0 / 60.0, &view);
    editor.overlay_mut().pin_reference();
    editor.frame(&gpu, &input, 1.0 / 60.0, &view);
    assert!(editor.overlay().pinned);
    let [sx, sy, sw, sh] = editor.scene_rect();
    assert!(sw >= 200 && sh >= 100);
    let ref_tex = editor.reference_texture().expect("pinned reference A");
    let ref_bytes = read(&gpu, ref_tex, [sw, sh]);
    let blue_px = [ref_bytes[0], ref_bytes[1], ref_bytes[2], ref_bytes[3]];

    // Frame 3: switch live scene B to ORANGE with A/B split at 0.5.
    editor.app_mut().color = orange;
    editor.overlay_mut().set_split(0.5);
    editor.frame(&gpu, &input, 1.0 / 60.0, &view);
    let live_bytes = read(&gpu, editor.scene_texture().expect("live B"), [sw, sh]);
    let orange_px = [live_bytes[0], live_bytes[1], live_bytes[2], live_bytes[3]];
    assert_ne!(blue_px, orange_px);

    let composed = read(&gpu, &surface, SIZE);
    let pixel_at = |buf: &[u8], px_x: u32, px_y: u32| -> [u8; 4] {
        let i = ((px_y * SIZE[0] + px_x) * 4) as usize;
        [buf[i], buf[i + 1], buf[i + 2], buf[i + 3]]
    };
    let mid_y = sy + sh / 2;
    assert_eq!(
        pixel_at(&composed, sx + sw / 4, mid_y),
        blue_px,
        "left half must match pinned reference A"
    );
    assert_eq!(
        pixel_at(&composed, sx + (3 * sw) / 4, mid_y),
        orange_px,
        "right half must match live viewport B"
    );
    assert_eq!(
        pixel_at(&composed, sx + sw / 2, mid_y),
        DIVIDER_COLOR.to_array(),
        "vertical split divider must be drawn at midpoint"
    );

    // Frame 4: toggle top-down elevation/contour map view.
    editor.overlay_mut().contour_size = 16;
    editor.overlay_mut().contour_step = 4;
    editor.overlay_mut().set_contour(true);
    editor.frame(&gpu, &input, 1.0 / 60.0, &view);
    assert!(editor.overlay().grid.is_some());
    let contour_buf = read(&gpu, &surface, SIZE);
    let mut colors = std::collections::BTreeSet::new();
    for cy in (sh / 4)..((3 * sh) / 4) {
        for cx in (sw / 4)..((3 * sw) / 4) {
            colors.insert(pixel_at(&contour_buf, sx + cx, sy + cy));
        }
    }
    assert!(
        colors.len() >= 4,
        "expected multi-band top-down contour map in viewport, got {} colors",
        colors.len()
    );
    assert!(
        !colors.contains(&orange_px),
        "contour view must replace the live solid-orange viewport"
    );
}

#[allow(
    clippy::disallowed_methods,
    reason = "anchor instant for simulated idle schedule verification"
)]
fn idle_anchor() -> Instant {
    Instant::now()
}

/// Builds a real streamed `Flythrough` (`--source ruins --shot cliff`) wrapped in `Editor::new`
/// on lavapipe (`160x90` render inside an `800x480` editor surface).
fn init_streamed_ruins_editor(
    adapter: wgpu::Adapter,
) -> (Editor<Flythrough>, Gpu, wgpu::Texture, wgpu::TextureView) {
    let args = flythrough::cli::parse_args_from(
        [
            "--headless",
            "--source",
            "ruins",
            "--seed",
            "1",
            "--shot",
            "cliff",
            "--time",
            "16:30",
            "--lamp",
            "off",
            "--far-field",
            "off",
            "--residency",
            "4,5",
            "--light-radius",
            "1",
            "--pre-roll",
            "off",
            "--near",
            "0",
            "--coarse",
            "16",
            "--bake-slice",
            "40,40,40",
            "--queue-census",
            "--render",
            "160x90",
            "--upscaler",
            "off",
        ]
        .map(String::from)
        .to_vec(),
    )
    .expect("ruins args parse");
    let fly: Flythrough =
        flythrough::setup::flythrough(flythrough::app::start_clock(), args).expect("flythrough");
    let surface_size = [800, 480];
    let mut editor = Editor::new(fly);
    let (features, limits) = editor.device_request(&adapter);
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_features: features,
        required_limits: limits,
        ..Default::default()
    }))
    .expect("a device");
    let gpu = Gpu {
        adapter,
        device,
        queue,
        surface_format: FORMAT,
        surface_color_space: None,
        size: surface_size,
    };
    editor.init(&gpu);
    let surface = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("surface"),
        size: wgpu::Extent3d {
            width: surface_size[0],
            height: surface_size[1],
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = surface.create_view(&wgpu::TextureViewDescriptor::default());
    (editor, gpu, surface, view)
}

/// Drives `plan_redraw` over `1.5 s` of simulated idle time on a settled `Editor`, asserting
/// `<= 2` redraws (initial + 1 Hz heartbeat), `WaitUntil` mid-interval, and immediate wakes on
/// both input and inspect commands.
fn assert_idle_throttle_and_wakes(
    editor: &mut Editor<Flythrough>,
    gpu: &Gpu,
    view: &wgpu::TextureView,
) {
    let input = Input::default();
    let t0 = idle_anchor();
    let step = Duration::from_millis(16);
    let mut last_frame: Option<Instant> = None;
    let mut redraws = 0u32;
    for tick in 0..=94u32 {
        let now = t0 + step * tick;
        if now - t0 > Duration::from_millis(1500) {
            break;
        }
        let plan = plan_redraw(
            now,
            last_frame,
            None,
            Pacing::Unthrottled,
            editor.idle_redraw_interval(),
            false,
        );
        if matches!(plan, RedrawPlan::RedrawNow(_)) {
            redraws += 1;
            let dt = last_frame.map_or(1.0 / 60.0, |prev| (now - prev).as_secs_f32());
            last_frame = Some(now);
            assert_eq!(editor.frame(gpu, &input, dt, view), Flow::Continue);
            let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        }
    }
    assert!(
        redraws <= 2,
        "expected <= 2 redraws over 1.5 s settled idle on ruins, got {redraws}"
    );
    assert_eq!(redraws, 2);
    assert!(editor.is_idle_throttled());
    assert_eq!(editor.idle_redraw_interval(), Some(IDLE_HEARTBEAT));

    // Mid-interval sleeps via WaitUntil, then wakes immediately on input.
    let mid = last_frame.unwrap() + Duration::from_millis(200);
    assert_eq!(
        plan_redraw(
            mid,
            last_frame,
            None,
            Pacing::Unthrottled,
            editor.idle_redraw_interval(),
            false,
        ),
        RedrawPlan::WaitUntil(last_frame.unwrap() + IDLE_HEARTBEAT)
    );
    editor.mark_input_dirty();
    assert!(!editor.is_idle_throttled());
    assert_eq!(editor.idle_redraw_interval(), None);
    assert!(matches!(
        plan_redraw(
            mid,
            last_frame,
            None,
            Pacing::Unthrottled,
            editor.idle_redraw_interval(),
            false,
        ),
        RedrawPlan::RedrawNow(_)
    ));
    assert_eq!(editor.frame(gpu, &input, 0.2, view), Flow::Continue);
    let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
    assert!(
        editor.is_idle_throttled(),
        "must return to idle throttle after handling input frame"
    );

    // Inspect command wakes immediately on that exact frame and confirms `in view: 0 waiting`.
    let replies = editor.send_inspect_line("rows\tlight");
    assert!(
        replies
            .iter()
            .any(|line| line.contains("in view: 0 waiting")),
        "expected settled light row with `in view: 0 waiting`, got {replies:?}"
    );
    assert!(!editor.is_idle_throttled());
    assert_eq!(editor.idle_redraw_interval(), None);
    assert!(matches!(
        plan_redraw(
            mid + Duration::from_millis(100),
            Some(mid),
            None,
            Pacing::Unthrottled,
            editor.idle_redraw_interval(),
            false,
        ),
        RedrawPlan::RedrawNow(_)
    ));
    assert_eq!(editor.frame(gpu, &input, 0.1, view), Flow::Continue);
    let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
    assert!(
        editor.is_idle_throttled(),
        "must return to idle throttle after inspect wake frame"
    );
}

/// Plan 0164 Phase 4b: a real streamed `Flythrough` (`--source ruins`) wrapped in `Editor`
/// stays unthrottled while streaming/baking, transitions `is_settled() == true` and
/// `is_idle_throttled() == true` once residency and bake queue drain (even while mid/far-band
/// chunks keep `coarse > 0` at their band's target tier), drops to `<= 2` redraws over `1.5 s`
/// of simulated idle time, and wakes immediately on input or inspect commands (`< 15 s` on
/// lavapipe).
#[test]
fn streamed_ruins_editor_settles_and_throttles_idle_redraws() {
    let Some(adapter) = svet_render::test_support::software_adapter() else {
        return;
    };
    let (mut editor, gpu, _surface, view) = init_streamed_ruins_editor(adapter);
    let input = Input::default();

    // Frame 1 must not engage idle throttling while streaming/baking is active.
    assert_eq!(
        editor.frame(&gpu, &input, 1.0 / 60.0, &view),
        Flow::Continue
    );
    assert!(
        !editor.app().is_settled(),
        "frame 1 must not report settled while streaming/baking"
    );
    assert!(
        !editor.is_idle_throttled(),
        "editor must not throttle while streaming/baking"
    );
    assert_eq!(editor.idle_redraw_interval(), None);

    // Step frames until the streamed ruins world and bake queue settle, confirming active baking
    // holds off throttling past the 32-frame still-camera window.
    let mut saw_unsettled_past_still_window = false;
    let mut settled_at = None;
    for frame in 2..=180u32 {
        assert_eq!(
            editor.frame(&gpu, &input, 1.0 / 60.0, &view),
            Flow::Continue
        );
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
        if editor.app().is_settled() && editor.is_idle_throttled() {
            settled_at = Some(frame);
            break;
        }
        if frame > 32 {
            saw_unsettled_past_still_window = true;
            assert!(
                !editor.is_idle_throttled(),
                "editor must stay unthrottled while bake queue is still active (frame {frame})"
            );
            assert_eq!(editor.idle_redraw_interval(), None);
        }
    }
    let settled_frame = settled_at.unwrap_or_else(|| {
        let rows = editor.send_inspect_line("rows\tlight");
        panic!(
            "streamed ruins Editor did not settle within 180 frames: app.is_settled={}, editor.is_idle_throttled={}, light rows={rows:?}",
            editor.app().is_settled(),
            editor.is_idle_throttled(),
        );
    });
    assert!(
        settled_frame > 32 && saw_unsettled_past_still_window,
        "ruins cliff must actively bake past the 32-frame still window before settling (settled at {settled_frame})"
    );
    assert!(editor.app().is_settled());
    assert!(editor.is_idle_throttled());
    assert_eq!(editor.idle_redraw_interval(), Some(IDLE_HEARTBEAT));

    assert_idle_throttle_and_wakes(&mut editor, &gpu, &view);
}

fn write_neon_vox_fixture() -> std::path::PathBuf {
    let mut vox = VoxFile::default();
    vox.palette[1] = [250, 20, 230, 255]; // vivid magenta diffuse
    vox.palette[2] = [20, 245, 255, 255]; // vivid cyan emissive
    let mut voxels = Vec::new();
    for z in 0..6u8 {
        for y in 0..6u8 {
            for x in 0..6u8 {
                let idx = if (x + y + z) % 2 == 0 { 1 } else { 2 };
                voxels.push([x, y, z, idx]);
            }
        }
    }
    vox.models.push(VoxModel {
        size: [6, 6, 6],
        voxels,
    });
    vox.materials[2] = VoxMaterial {
        kind: VoxMaterialKind::Emit { emit: 1.0, flux: 1 },
    };
    let dir = std::env::temp_dir().join(format!("svet-gpu-import-{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let vox_path = dir.join("neon_cube.vox");
    std::fs::write(&vox_path, svet_assets::encode(&vox)).expect("write vox fixture");
    vox_path
}

/// Plan 0170 Phase 3 done-when (`< 25 s` on lavapipe, `#[ignore = "soak"]`; RTX per-phase):
/// dropping a multi-color `.vox` into a live `Editor<Flythrough>` session appends its new palette
/// rows without resetting the scene (`frame > 0`, tick monotonic), Left-Click stamps the model
/// into the world, and its newly imported vivid palette colors appear in `scene_texture`.
#[test]
#[ignore = "soak"]
fn live_vox_import_stamps_and_renders_new_palette_without_resetting_scene() {
    let Some(adapter) = svet_render::test_support::any_adapter() else {
        return;
    };
    let vox_path = write_neon_vox_fixture();

    let args = flythrough::cli::parse_args_from(
        [
            "--headless",
            "--level",
            "--view",
            "albedo",
            "--upscaler",
            "off",
            "--render",
            "window",
            "--pre-roll",
            "off",
            "--near",
            "0",
            "--coarse",
            "0",
        ]
        .map(String::from)
        .to_vec(),
    )
    .expect("parses");
    let fly: Flythrough =
        flythrough::setup::flythrough(flythrough::app::start_clock(), args).expect("flythrough");
    let layout = Layout {
        top: 24.0,
        tools: 0.0,
        bottom: 24.0,
        dock: 0.0,
        left: 0.0,
        right: 256.0,
        resizable: false,
    };
    let mut editor = Editor::with_layout(fly, layout);
    let (features, limits) = editor.device_request(&adapter);
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_features: features,
        required_limits: limits,
        ..Default::default()
    }))
    .expect("a device");
    let gpu = Gpu {
        adapter,
        device,
        queue,
        surface_format: FORMAT,
        surface_color_space: None,
        size: SIZE,
    };
    editor.init(&gpu);
    let surface = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("surface"),
        size: wgpu::Extent3d {
            width: SIZE[0],
            height: SIZE[1],
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = surface.create_view(&wgpu::TextureViewDescriptor::default());

    let idle = Input::default();
    for _ in 0..FRAMES {
        assert_eq!(editor.frame(&gpu, &idle, 1.0 / 60.0, &view), Flow::Continue);
    }
    let [_, _, w, h] = editor.scene_rect();
    let tick_before = editor.app().held().expect("run active").1;
    assert!(tick_before > 0, "run must already be live before import");
    let before = read(&gpu, editor.scene_texture().expect("scene"), [w, h]);

    let count_neon = |rgba: &[u8]| -> usize {
        rgba.chunks_exact(4)
            .filter(|px| {
                let (r, g, b) = (px[0], px[1], px[2]);
                let magenta = r > 160 && b > 140 && g < 120;
                let cyan = g > 170 && b > 170 && r < 130;
                magenta || cyan
            })
            .count()
    };
    let neon_before = count_neon(&before);

    // Import live via OS drag-and-drop without resetting the world.
    assert_eq!(
        editor.handle_viewport_event(ViewportEvent::DroppedFile(vox_path.clone())),
        Some(true)
    );
    assert_eq!(
        editor
            .active_placement()
            .as_ref()
            .map(|a| (a.picker, a.value.as_str())),
        Some(("choose a structure", "neon_cube"))
    );
    let _ = editor.send_inspect_line("set\tclear box\ton");
    let _ = editor.send_inspect_line("set\tstructure scale\t2");
    let _ = editor.send_inspect_line("set\tsnap\tground");
    assert_eq!(editor.frame(&gpu, &idle, 1.0 / 60.0, &view), Flow::Continue);

    // Left-Click stamps the imported `.vox` into the world, then exit placement so only stamped
    // world voxels (no ghost) remain in the scene.
    let mut click = Input::default();
    click.button_down(MouseButton::Left);
    assert_eq!(
        editor.frame(&gpu, &click, 1.0 / 60.0, &view),
        Flow::Continue
    );
    let _ = editor.send_inspect_line("set\tchoose a structure\tnone");
    for _ in 0..3 {
        assert_eq!(editor.frame(&gpu, &idle, 1.0 / 60.0, &view), Flow::Continue);
    }
    let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());

    let tick_after = editor.app().held().expect("run still active").1;
    assert!(
        tick_after > tick_before,
        "world must not reset on live import (tick_before={tick_before}, tick_after={tick_after})"
    );
    let after = read(&gpu, editor.scene_texture().expect("scene"), [w, h]);
    let neon_after = count_neon(&after);
    assert!(
        neon_after >= neon_before + 20,
        "stamped imported .vox palette colors must render in scene_texture (neon={neon_before}->{neon_after})"
    );

    let _ = std::fs::remove_file(&vox_path);
}

/// Plan 0171 Phase 3 (`< 10 s` on lavapipe): `svet-editor` renders cleanly with the `Profiler`
/// dock tab open on a live world, populates real `FRAME_PASSES` + `gpu:egui` pass durations in
/// the typed snapshot, draws the graph/timeline/GPU pass bars, and freezes/steps cleanly.
#[test]
fn profiler_tab_open_renders_live_world_and_gpu_passes() {
    use svet_render::FRAME_PASSES;
    use svet_runtime::profiler::ProfilerControl;

    let Some(adapter) = svet_render::test_support::any_adapter() else {
        return;
    };
    let args = flythrough::cli::parse_args_from(
        [
            "--headless",
            "--level",
            "--render",
            "160x90",
            "--upscaler",
            "off",
            "--pre-roll",
            "off",
            "--near",
            "0",
            "--coarse",
            "0",
        ]
        .map(String::from)
        .to_vec(),
    )
    .expect("parses");
    let fly: Flythrough =
        flythrough::setup::flythrough(flythrough::app::start_clock(), args).expect("flythrough");
    let surface_size = [800, 480];
    let mut editor = Editor::new(fly);
    editor.set_profiler_active(true);
    editor.set_profiler_recording(true);

    let (features, limits) = editor.device_request(&adapter);
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_features: features,
        required_limits: limits,
        ..Default::default()
    }))
    .expect("a device");
    let gpu = Gpu {
        adapter,
        device,
        queue,
        surface_format: FORMAT,
        surface_color_space: None,
        size: surface_size,
    };
    editor.init(&gpu);
    let surface = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("surface"),
        size: wgpu::Extent3d {
            width: surface_size[0],
            height: surface_size[1],
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = surface.create_view(&wgpu::TextureViewDescriptor::default());
    let input = Input::default();

    // Run enough frames for both the world PassTimer and egui PassTimer to resolve timestamps.
    for _ in 0..6 {
        assert_eq!(
            editor.frame(&gpu, &input, 1.0 / 60.0, &view),
            Flow::Continue
        );
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
    }
    let egui_ms = editor
        .read_egui_gpu_ms()
        .expect("egui GPU PassTimer should report on adapter with TIMESTAMP_QUERY");
    assert!(
        egui_ms > 0.0 && egui_ms.is_finite(),
        "expected finite positive egui GPU pass duration, got {egui_ms}"
    );
    // One more frame so the updated egui_gpu_ms flows into ProfilerUi::draw().
    assert_eq!(
        editor.frame(&gpu, &input, 1.0 / 60.0, &view),
        Flow::Continue
    );
    let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());

    assert!(editor.profiler_active());
    let snap = editor
        .last_profiler_snapshot()
        .expect("Profiler tab open must populate typed snapshot");
    assert!(
        snap.frames.len() >= 3,
        "expected >= 3 recorded frames, got {}",
        snap.frames.len()
    );
    let active = editor
        .model()
        .profiler
        .active_frame()
        .expect("active frame present");
    assert!(active.wall_ms > 0.0 && active.wall_ms.is_finite());
    assert!(
        active
            .gpu_pass_ms("egui")
            .is_some_and(|ms| ms > 0.0 && ms.is_finite()),
        "active frame must contain positive gpu:egui pass duration: {:?}",
        active.gpu_passes
    );
    assert!(
        active.gpu_total_ms() > 0.0,
        "active frame must have positive total GPU pass time"
    );
    assert!(
        editor
            .model()
            .profiler
            .last_rendered_passes
            .iter()
            .any(|(n, ms)| n == "gpu:egui" && *ms > 0.0),
        "rendered GPU pass bars must include positive gpu:egui"
    );
    let rendered_len = editor.model().profiler.last_rendered_passes.len();
    assert!(
        rendered_len == FRAME_PASSES.len() + 1 || rendered_len == 1,
        "rendered GPU pass bars should contain FRAME_PASSES + gpu:egui (or gpu:egui when frame timer waits), got {rendered_len}"
    );
    assert!(editor.model().profiler.last_graph_rect.is_some());
    assert!(editor.model().profiler.timeline.last_plot_rect.is_some());

    // Freeze and step cleanly on live GPU session.
    assert_eq!(
        editor.send_profiler_control(ProfilerControl::Freeze),
        Ok(None)
    );
    assert!(editor.model().profiler.frozen);
    editor.model_mut().profiler.step_selected(-1);
    assert_eq!(
        editor.frame(&gpu, &input, 1.0 / 60.0, &view),
        Flow::Continue
    );
}

/// Plan 0186 Phase 2 (`< 8 s` on lavapipe): renders frames with the floating `GPU time` and
/// `CPU time` Timing HUD enabled and expanded on lavapipe with zero validation errors, visible
/// card pixels over the viewport, and finite surface output.
#[test]
fn timing_hud_renders_on_lavapipe() {
    let Some(adapter) = svet_render::test_support::software_adapter() else {
        return;
    };
    let solid = wgpu::Color {
        r: 0.12,
        g: 0.22,
        b: 0.36,
        a: 1.0,
    };
    let layout = Layout {
        top: 24.0,
        tools: 0.0,
        bottom: 24.0,
        dock: 0.0,
        left: 0.0,
        right: 160.0,
        resizable: false,
    };
    let mut editor = Editor::with_layout(SolidApp::new(solid), layout);
    editor.set_timing_hud_visible(true);
    editor.timing_hud_mut().expand_all();

    let (features, limits) = editor.device_request(&adapter);
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_features: features,
        required_limits: limits,
        ..Default::default()
    }))
    .expect("a device");
    let gpu = Gpu {
        adapter,
        device,
        queue,
        surface_format: FORMAT,
        surface_color_space: None,
        size: SIZE,
    };
    editor.init(&gpu);
    let surface = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("surface"),
        size: wgpu::Extent3d {
            width: SIZE[0],
            height: SIZE[1],
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = surface.create_view(&wgpu::TextureViewDescriptor::default());
    let input = Input::default();

    for _ in 0..4u64 {
        assert_eq!(
            editor.frame(&gpu, &input, 1.0 / 60.0, &view),
            Flow::Continue
        );
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
    }
    assert_eq!(
        editor.timing_hud().len(),
        4,
        "Editor::frame -> poll_timing_hud() must populate the Timing HUD ring naturally"
    );

    let gpu_rect = editor
        .timing_hud()
        .last_gpu_card_rect
        .expect("GPU time card painted");
    let cpu_rect = editor
        .timing_hud()
        .last_cpu_card_rect
        .expect("CPU time card painted");
    assert!(!editor.timing_hud().last_gpu_rows.is_empty());
    assert!(!editor.timing_hud().last_cpu_rows.is_empty());

    let composed = read(&gpu, &surface, SIZE);
    assert_eq!(composed.len(), (SIZE[0] * SIZE[1] * 4) as usize);
    let scene_px = read(
        &gpu,
        editor.scene_texture().expect("scene target"),
        [editor.scene_rect()[2], editor.scene_rect()[3]],
    );
    let bg_px = [scene_px[0], scene_px[1], scene_px[2], scene_px[3]];

    let sample_diff = |rect: egui::Rect| -> usize {
        let x0 = (rect.min.x.max(0.0) as u32).min(SIZE[0]);
        let y0 = (rect.min.y.max(0.0) as u32).min(SIZE[1]);
        let x1 = (rect.max.x.ceil().max(0.0) as u32).min(SIZE[0]);
        let y1 = (rect.max.y.ceil().max(0.0) as u32).min(SIZE[1]);
        let mut changed = 0usize;
        for py in y0..y1 {
            for px in x0..x1 {
                let i = ((py * SIZE[0] + px) * 4) as usize;
                if composed[i..i + 4] != bg_px {
                    changed += 1;
                }
            }
        }
        changed
    };
    assert!(
        sample_diff(gpu_rect) > 50,
        "GPU time card must paint visible pixels over the scene"
    );
    assert!(
        sample_diff(cpu_rect) > 50,
        "CPU time card must paint visible pixels over the scene"
    );
}

/// Plan 0199 Phase 2: `Tab::Specimens` renders its protocol-driven catalog, knob sliders and
/// live stats bar on lavapipe (`< 8 s`) with 100 % finite non-uniform pixels.
#[test]
fn specimens_tab_renders_catalog_knobs_and_stats_on_lavapipe() {
    let Some(adapter) = svet_render::test_support::software_adapter() else {
        return;
    };
    let solid = wgpu::Color {
        r: 0.19,
        g: 0.25,
        b: 0.35,
        a: 1.0,
    };
    let layout = Layout {
        top: 24.0,
        tools: 0.0,
        bottom: 24.0,
        dock: 180.0,
        left: 0.0,
        right: 0.0,
        resizable: false,
    };
    let mut editor = Editor::with_layout(SolidApp::new(solid), layout);
    editor.model_mut().bottom.tab = svet_editor::ui::bottom::Tab::Specimens;
    // Populate `SpecimensState` through the exact protocol parser (zero host coupling).
    for line in [
        "specimen\tlist",
        "specimen\toak\tbroadleaf\tOak",
        "specimen\tspruce\tconifer\tSpruce",
        "end",
    ] {
        if line == "specimen\tlist" {
            editor.model_mut().specimens.begin(line);
        } else {
            let parsed = svet_editor::line::parse(line);
            editor.model_mut().specimens.take(&parsed);
        }
    }
    editor.model_mut().specimens.begin("specimen\tload\toak");
    for line in [
        "ok\tspecimen\tload\toak\t0123456789abcdef",
        "knob\theight\tint\t170\t10..560",
        "knob\thabit\tenum\tnatural\tnatural|sapling|ancient|dead-snag",
        "stat\tvoxels\t14200",
        "stat\tbricks\t64",
        "stat\tbytes\t48120",
        "stat\tbuild_us\t4200",
        "end",
    ] {
        let parsed = svet_editor::line::parse(line);
        editor.model_mut().specimens.take(&parsed);
    }

    let (features, limits) = editor.device_request(&adapter);
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_features: features,
        required_limits: limits,
        ..Default::default()
    }))
    .expect("a device");
    let gpu = Gpu {
        adapter,
        device,
        queue,
        surface_format: FORMAT,
        surface_color_space: None,
        size: SIZE,
    };
    editor.init(&gpu);
    let surface = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("specimens_surface"),
        size: wgpu::Extent3d {
            width: SIZE[0],
            height: SIZE[1],
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = surface.create_view(&wgpu::TextureViewDescriptor::default());
    let input = Input::default();
    for _ in 0..2 {
        assert_eq!(
            editor.frame(&gpu, &input, 1.0 / 60.0, &view),
            Flow::Continue
        );
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
    }
    let composed = read(&gpu, &surface, SIZE);
    assert_eq!(composed.len(), (SIZE[0] * SIZE[1] * 4) as usize);

    // Render the same dock geometry on `Tab::Log` so we verify `Tab::Specimens` actually paints
    // its catalog, knobs and stats inside the dock band rather than only shared chrome.
    editor.model_mut().bottom.tab = svet_editor::ui::bottom::Tab::Log;
    for _ in 0..2 {
        assert_eq!(
            editor.frame(&gpu, &input, 1.0 / 60.0, &view),
            Flow::Continue
        );
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
    }
    let log_composed = read(&gpu, &surface, SIZE);

    // Bottom dock (`y in 156..336`, above the 24 px status bar) must contain painted UI widgets
    // distinct from both flat panel fill and `Tab::Log`.
    let fill = editor.panel_fill();
    let dock_y0 = SIZE[1] - 24 - 180;
    let dock_y1 = SIZE[1] - 24;
    let dock_start = (SIZE[0] * dock_y0 * 4) as usize;
    let dock_end = (SIZE[0] * dock_y1 * 4) as usize;
    let painted = composed[dock_start..dock_end]
        .chunks_exact(4)
        .filter(|px| *px != fill)
        .count();
    let diff_from_log = composed[dock_start..dock_end]
        .chunks_exact(4)
        .zip(log_composed[dock_start..dock_end].chunks_exact(4))
        .filter(|(a, b)| a != b)
        .count();
    assert!(
        painted > 500,
        "Tab::Specimens dock must paint visible catalog, sliders and stats (painted={painted})"
    );
    assert!(
        diff_from_log > 500,
        "Tab::Specimens dock must differ substantially from Tab::Log (diff_from_log={diff_from_log})"
    );
}

/// Plan 0181 Phase 3 (`< 25 s` on lavapipe, `#[ignore = "soak"]`; RTX per-phase): arming
/// `Fire Plume` in `svet-editor` and clicking inside the 3D viewport spawns a live glowing fire
/// plume visible in `scene_texture` (`R > G > B`, clear luminous core over the unlit cave).
#[test]
#[ignore = "soak"]
fn editor_viewport_click_spawns_live_glowing_fire_plume() {
    let Some(adapter) = svet_render::test_support::any_adapter() else {
        return;
    };
    let args = flythrough::cli::parse_args_from(
        [
            "--headless",
            "--level",
            "--lamp",
            "off",
            "--volumetrics",
            "low",
            "--render",
            "window",
            "--pre-roll",
            "off",
            "--near",
            "0",
            "--coarse",
            "0",
        ]
        .map(String::from)
        .to_vec(),
    )
    .expect("parses");
    let fly: Flythrough =
        flythrough::setup::flythrough(flythrough::app::start_clock(), args).expect("flythrough");
    let layout = Layout {
        top: 24.0,
        tools: 0.0,
        bottom: 24.0,
        dock: 0.0,
        left: 0.0,
        right: 220.0,
        resizable: false,
    };
    let mut editor = Editor::with_layout(fly, layout);
    let (features, limits) = editor.device_request(&adapter);
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
        required_features: features,
        required_limits: limits,
        ..Default::default()
    }))
    .expect("a device");
    let gpu = Gpu {
        adapter,
        device,
        queue,
        surface_format: FORMAT,
        surface_color_space: None,
        size: SIZE,
    };
    editor.init(&gpu);
    let surface = gpu.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("media_spawn_surface"),
        size: wgpu::Extent3d {
            width: SIZE[0],
            height: SIZE[1],
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: FORMAT,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
    });
    let view = surface.create_view(&wgpu::TextureViewDescriptor::default());
    let input = Input::default();
    for _ in 0..FRAMES {
        assert_eq!(
            editor.frame(&gpu, &input, 1.0 / 60.0, &view),
            Flow::Continue
        );
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
    }
    let [sx, sy, sw, sh] = editor.scene_rect();
    let before = read(
        &gpu,
        editor.scene_texture().expect("scene target exists"),
        [sw, sh],
    );

    // Arm `Fire Plume` via the placement protocol picker, then click inside the bare 3D viewport.
    let rep = editor.send_inspect_line("set\tplace media\tFire Plume");
    assert_eq!(rep, ["ok\tplace media\tFire Plume"]);
    let click_pos = egui::pos2(sx as f32 + sw as f32 * 0.5, sy as f32 + sh as f32 * 0.45);
    editor.handle_viewport_event(ViewportEvent::CursorMoved(click_pos));
    let consumed = editor.handle_viewport_event(ViewportEvent::MouseButton {
        button: MouseButton::Left,
        state: svet_app::winit::event::ElementState::Pressed,
    });
    assert_eq!(consumed, Some(true));
    assert_eq!(
        editor.model().tree.media.len(),
        1,
        "viewport click must spawn one live Fire Plume"
    );
    assert_eq!(editor.model().tree.media[0].kind, "fire");
    assert_eq!(editor.model().selected.as_deref(), Some("media-1"));

    for _ in 0..3 {
        assert_eq!(
            editor.frame(&gpu, &input, 1.0 / 60.0, &view),
            Flow::Continue
        );
        let _ = gpu.device.poll(wgpu::PollType::wait_indefinitely());
    }
    let after = read(
        &gpu,
        editor.scene_texture().expect("scene target exists"),
        [sw, sh],
    );

    let mut warm_glow_pixels = 0usize;
    let mut peak_r_delta = 0u8;
    for (b, a) in before.chunks_exact(4).zip(after.chunks_exact(4)) {
        let dr = a[0].saturating_sub(b[0]);
        peak_r_delta = peak_r_delta.max(dr);
        if dr >= 40 && a[0] > a[1] && a[1] > a[2] && a[0] >= 100 {
            warm_glow_pixels += 1;
        }
    }
    println!(
        "editor viewport fire spawn: warm_glow_pixels={warm_glow_pixels}, peak_r_delta={peak_r_delta}/255, scene={sw}x{sh}"
    );
    assert!(
        warm_glow_pixels >= 40 && peak_r_delta >= 80,
        "clicking in viewport with Fire Plume armed must render a live glowing fire plume in scene_texture (warm_glow_pixels={warm_glow_pixels}, peak_r_delta={peak_r_delta})"
    );
}
