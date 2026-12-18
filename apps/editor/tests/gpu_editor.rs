//! The editor's frame on the software adapter (Plan 0138 Phase 1): the run renders into the
//! scene panel's target and the panels are drawn around it into the surface, the scene's
//! texels reaching the surface as written.

use flythrough::app::Flythrough;
use svet_app::{App, Gpu, Input};
use svet_editor::app::{Editor, Layout};
use svet_render::wgpu;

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
}
