//! The editor's GPU tests on the software adapter (lavapipe):
//! - `egui_gpu_timer_reads_nonzero_ms` (Plan 0164 Phase 1, `< 25 s` on lavapipe): runs `Editor`
//!   over a minimal `InspectApp` and verifies non-zero `egui-wgpu` GPU `PassTimer` readout.
//! - `overlays_pin_ab_split_and_top_down_contour_on_lavapipe` (Plan 0164 Phase 3, `< 25 s` on
//!   lavapipe): verifies pinning reference frame A, splitting at `0.5` (left = A, right = live B),
//!   and toggling the top-down elevation/contour map view.
//! - `the_scene_rect_is_the_runs_target` (Plan 0138 Phase 1, soak): renders `Flythrough` into
//!   the scene panel's target and checks the scene's texels reach the surface byte for byte.

use flythrough::app::Flythrough;
use svet_app::{App, Flow, Gpu, Input};
use svet_editor::app::{Editor, InspectApp, Layout};
use svet_editor::ui::overlay::DIVIDER_COLOR;
use svet_render::wgpu;
use svet_runtime::inspect::{ElevationGrid, Glance, Host, Session};

/// The surface: 640 x 360, `Rgba8Unorm` as the headless shell makes it.
const SIZE: [u32; 2] = [640, 360];
const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Unorm;

/// The frames drawn before the read: the run's first draws its loading screen; the third is
/// the world's.
const FRAMES: u32 = 3;
/// The scene rows the glance row covers: drawn 4 points down in a 13-point monospace font.
const OVERLAY_TOP: u32 = 24;
/// The side of the bottom-left square the axis gizmo stays in: 26-point axes and their
/// letters about a center 36 points in from the corner.
const GIZMO: u32 = 72;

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

/// One headless editor frame at 640 x 360 whose fixed panels leave a 384 x 216 scene panel
/// (no hierarchy, a 256-point inspector, a 24-point bar and a 120-point status bar): the composed frame's
/// scene rect equals the run's offscreen target read back in that frame, byte for byte, outside
/// the glance row and the axis gizmo drawn over it (Plan 0138 Phase 6's pick), which change
/// some pixel; and a pixel of the inspector's margin is the panels' fill. About 40 s on lavapipe (a guess from
/// `gpu_inspect`'s 41 s for the same level), over the soak line.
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
            "--render",
            "640x360",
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
    let target = read(&gpu, scene, [w, h]);
    let composed = read(&gpu, &surface, SIZE);
    // The overlays the picks draw over the view: the glance row along its top
    // (`OVERLAY_TOP` rows) and the axis gizmo in its bottom-left corner (`GIZMO` square).
    let overlay = |cx: u32, cy: u32| cy < OVERLAY_TOP || (cx < GIZMO && cy >= h - GIZMO);
    let (mut differ, mut under) = (Vec::new(), 0);
    for row in 0..h {
        let a = &target[(row * w * 4) as usize..((row + 1) * w * 4) as usize];
        let start = (((y + row) * SIZE[0] + x) * 4) as usize;
        let b = &composed[start..start + (w * 4) as usize];
        for (col, (p, q)) in a.chunks(4).zip(b.chunks(4)).enumerate() {
            if p != q {
                if overlay(col as u32, row) {
                    under += 1;
                } else {
                    differ.push((col, row));
                }
            }
        }
    }
    assert_eq!(
        differ.len(),
        0,
        "scene pixels outside the overlays that differ from the run's target, first {:?}",
        differ.iter().take(8).collect::<Vec<_>>()
    );
    assert!(under > 0, "the glance row and the gizmo draw over the view");
    // The target holds a picture, not one colour.
    assert!(target.chunks(4).any(|p| p != &target[..4]));
    // The inspector's left margin, halfway down the scene's height.
    let (px, py) = (x + w + 4, y + h / 2);
    let at = ((py * SIZE[0] + px) * 4) as usize;
    assert_eq!(composed[at..at + 4], editor.panel_fill());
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
}

impl App for SolidApp {
    fn init(&mut self, _gpu: &Gpu) {}

    fn frame(&mut self, gpu: &Gpu, _input: &Input, _dt: f32, surface: &wgpu::TextureView) -> Flow {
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
}

/// Plan 0164 Phase 1: `Editor` instruments the `egui-wgpu` render pass with `PassTimer` and
/// reads back a finite, non-zero GPU pass duration on lavapipe (`< 25 s`).
#[test]
fn egui_gpu_timer_reads_nonzero_ms() {
    let Some(adapter) = svet_render::test_support::software_adapter() else {
        return;
    };
    let mut editor = Editor::new(SolidApp {
        color: wgpu::Color {
            r: 0.1,
            g: 0.3,
            b: 0.6,
            a: 1.0,
        },
        host: SolidHost,
    });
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
    let mut editor = Editor::with_layout(
        SolidApp {
            color: blue,
            host: SolidHost,
        },
        layout,
    );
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
    for cy in (OVERLAY_TOP + 4)..(sh - 4) {
        for cx in 4..(sw - 4) {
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
